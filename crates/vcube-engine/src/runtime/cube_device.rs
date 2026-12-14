//! The CUBE device: its PCI configuration space, registers, shared memory and interrupts,
//! served to QEMU over vfio-user ([`crate::runtime::vfio_user`]), and the host's end of its rings.

use crate::runtime::vfio_user::{self, IrqAction, IrqInfo, RegionInfo};
use cube_protocol::layout::{Layout, ShmHeader};
use cube_protocol::pci::{self, reg, status, vector};
use cube_protocol::ring::{self, Consumer, Producer, RingError};
use cube_protocol::{Message, PROTOCOL_VERSION};
use parking_lot::{Condvar, Mutex};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CONFIG_SIZE: usize = 256;
const MSIX_CAP: usize = 0x40;
/// The command register's INTx-disable bit, in its high byte.
const INTX_DISABLE: u8 = 1 << 2;

/// What happens to the device, for the host to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CubeEvent {
    /// The guest's driver mapped the shared memory and set DRIVER_OK.
    GuestReady { features: u64 },
    /// The guest reset the device (its driver stopped or the guest rebooted).
    GuestReset,
}

/// The shared memory, mapped in this process.
struct Shm {
    fd: OwnedFd,
    base: NonNull<u8>,
    size: usize,
}

unsafe impl Send for Shm {}
unsafe impl Sync for Shm {}

impl Shm {
    fn new(size: u64) -> io::Result<Self> {
        // SAFETY: plain system calls; the mapping is checked before use.
        unsafe {
            let fd = libc::memfd_create(c"virtualcube-cube".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let fd = OwnedFd::from_raw_fd(fd);
            if libc::ftruncate(fd.as_raw_fd(), size as libc::off_t) != 0 {
                return Err(io::Error::last_os_error());
            }
            let ptr = libc::mmap(std::ptr::null_mut(), size as usize, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd.as_raw_fd(), 0);
            if ptr == libc::MAP_FAILED {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { fd, base: NonNull::new(ptr.cast()).unwrap(), size: size as usize })
        }
    }

    fn at(&self, offset: u64) -> NonNull<u8> {
        assert!((offset as usize) < self.size);
        // SAFETY: inside the mapping.
        unsafe { NonNull::new_unchecked(self.base.as_ptr().add(offset as usize)) }
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        // SAFETY: the mapping made in `new`.
        unsafe { libc::munmap(self.base.as_ptr().cast(), self.size) };
    }
}

struct Regs {
    guest_features: u64,
    status: u32,
    irq_status: u32,
    irq_mask: u32,
    generation: u32,
    config: [u8; CONFIG_SIZE],
    intx: Option<OwnedFd>,
    intx_masked: bool,
    msix: Vec<Option<OwnedFd>>,
}

struct Inner {
    shm: Shm,
    layout: Layout,
    host_features: u64,
    regs: Mutex<Regs>,
    tx: Mutex<Producer>,
    rx: Mutex<Consumer>,
    doorbell: Mutex<u64>,
    doorbell_cv: Condvar,
    ready: AtomicBool,
    events: crossbeam_channel::Sender<CubeEvent>,
}

fn signal(fd: &OwnedFd) {
    let one: u64 = 1;
    // SAFETY: an eventfd takes 8-byte writes.
    unsafe { libc::write(fd.as_raw_fd(), (&one as *const u64).cast(), 8) };
}

impl Inner {
    /// Writes a fresh header and empties both rings. Both ring handles are locked meanwhile,
    /// so no host thread is halfway through a record when the counters go back to zero.
    fn reset_shm(&self, generation: u32) {
        let _tx = self.tx.lock();
        let _rx = self.rx.lock();
        // SAFETY: the rings and header lie inside the mapping (the layout is valid); the guest
        // does not use the rings while its driver resets the device, and no host thread does
        // while the locks are held.
        unsafe {
            ring::reset(self.shm.at(self.layout.h2g_offset));
            ring::reset(self.shm.at(self.layout.g2h_offset));
            let header = std::slice::from_raw_parts_mut(self.shm.base.as_ptr(), cube_protocol::layout::HEADER_BYTES);
            ShmHeader { version: PROTOCOL_VERSION, generation, layout: self.layout }.write(header);
        }
    }

    fn raise(&self, vector: u16) {
        let mut guard = self.regs.lock();
        let regs = &mut *guard;
        if let Some(Some(fd)) = regs.msix.get(vector as usize) {
            signal(fd);
            return;
        }
        regs.irq_status |= 1 << vector;
        if regs.irq_mask & (1 << vector) == 0
            && !regs.intx_masked
            && regs.config[0x05] & INTX_DISABLE == 0
            && let Some(fd) = &regs.intx
        {
            // INTx is level-triggered and automasked: QEMU unmasks it once the guest has
            // read IRQ_STATUS.
            regs.intx_masked = true;
            signal(fd);
        }
    }

    fn read_reg(&self, offset: u32) -> u32 {
        let mut regs = self.regs.lock();
        match offset {
            reg::MAGIC => pci::REGS_MAGIC,
            reg::VERSION => PROTOCOL_VERSION,
            reg::HOST_FEATURES_LO => self.host_features as u32,
            reg::HOST_FEATURES_HI => (self.host_features >> 32) as u32,
            reg::GUEST_FEATURES_LO => regs.guest_features as u32,
            reg::GUEST_FEATURES_HI => (regs.guest_features >> 32) as u32,
            reg::STATUS => regs.status,
            reg::SHM_SIZE_LO => self.shm.size as u32,
            reg::SHM_SIZE_HI => (self.shm.size as u64 >> 32) as u32,
            reg::IRQ_STATUS => std::mem::take(&mut regs.irq_status),
            reg::IRQ_MASK => regs.irq_mask,
            reg::GENERATION => regs.generation,
            _ => 0,
        }
    }

    fn write_reg(&self, offset: u32, value: u32) {
        let mut regs = self.regs.lock();
        match offset {
            reg::GUEST_FEATURES_LO => regs.guest_features = (regs.guest_features & !0xFFFF_FFFF) | (value as u64 & self.host_features),
            reg::GUEST_FEATURES_HI => regs.guest_features = (regs.guest_features & 0xFFFF_FFFF) | (((value as u64) << 32) & self.host_features),
            reg::STATUS => {
                if value == 0 {
                    regs.generation = regs.generation.wrapping_add(1);
                    regs.status = 0;
                    regs.guest_features = 0;
                    regs.irq_status = 0;
                    let generation = regs.generation;
                    drop(regs);
                    self.ready.store(false, Ordering::SeqCst);
                    self.reset_shm(generation);
                    let _ = self.events.send(CubeEvent::GuestReset);
                    return;
                }
                let was_ready = regs.status & status::DRIVER_OK != 0;
                regs.status = value;
                if !was_ready && value & status::DRIVER_OK != 0 {
                    let features = regs.guest_features;
                    drop(regs);
                    self.ready.store(true, Ordering::SeqCst);
                    let _ = self.events.send(CubeEvent::GuestReady { features });
                }
            }
            reg::IRQ_MASK => regs.irq_mask = value,
            reg::DOORBELL => {
                drop(regs);
                *self.doorbell.lock() += 1;
                self.doorbell_cv.notify_all();
            }
            _ => {}
        }
    }
}

fn config_space() -> [u8; CONFIG_SIZE] {
    let mut c = [0u8; CONFIG_SIZE];
    let mut put = |at: usize, bytes: &[u8]| c[at..at + bytes.len()].copy_from_slice(bytes);
    put(0x00, &pci::VENDOR_ID.to_le_bytes());
    put(0x02, &pci::DEVICE_ID.to_le_bytes());
    put(0x06, &0x0010u16.to_le_bytes()); // status: capability list
    put(0x08, &[pci::REVISION]);
    put(0x09, &pci::CLASS_CODE.to_le_bytes()[..3]);
    put(0x0E, &[0x00]); // header type 0
    put(0x10, &0x0000_0000u32.to_le_bytes()); // BAR0: 32-bit memory
    put(0x14, &0x0000_0000u32.to_le_bytes()); // BAR1: 32-bit memory (MSI-X)
    put(0x18, &0x0000_000Cu32.to_le_bytes()); // BAR2: 64-bit prefetchable memory
    put(0x2C, &pci::SUBSYSTEM_VENDOR_ID.to_le_bytes());
    put(0x2E, &pci::SUBSYSTEM_ID.to_le_bytes());
    put(0x34, &[MSIX_CAP as u8]);
    put(0x3D, &[1]); // INTA#
    put(MSIX_CAP, &[0x11, 0x00]);
    put(MSIX_CAP + 2, &(vector::COUNT - 1).to_le_bytes());
    put(MSIX_CAP + 4, &(pci::MSIX_TABLE_OFFSET | pci::BAR_MSIX as u32).to_le_bytes());
    put(MSIX_CAP + 8, &(pci::MSIX_PBA_OFFSET | pci::BAR_MSIX as u32).to_le_bytes());
    c
}

/// The device side, which the vfio-user server drives.
pub struct CubeDevice {
    inner: Arc<Inner>,
}

/// The host side: messages to and from the guest agent, and the surface slots.
#[derive(Clone)]
pub struct CubeHost {
    inner: Arc<Inner>,
}

/// Creates the device with `shm_size` bytes of shared memory, offering `features`.
pub fn new(shm_size: u64, features: u64) -> io::Result<(CubeDevice, CubeHost, crossbeam_channel::Receiver<CubeEvent>)> {
    let layout = Layout::for_size(shm_size).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
    let shm = Shm::new(shm_size)?;
    // SAFETY: the ring areas lie inside the mapping (the layout is valid) and are 64-byte
    // aligned; this process holds the only producer of h2g and the only consumer of g2h.
    let (tx, rx) = unsafe { (Producer::new(shm.at(layout.h2g_offset), layout.ring_capacity), Consumer::new(shm.at(layout.g2h_offset), layout.ring_capacity)) };
    let (events, events_rx) = crossbeam_channel::unbounded();
    let inner = Arc::new(Inner {
        shm,
        layout,
        host_features: features,
        regs: Mutex::new(Regs {
            guest_features: 0,
            status: 0,
            irq_status: 0,
            irq_mask: 0,
            generation: 0,
            config: config_space(),
            intx: None,
            intx_masked: false,
            msix: (0..vector::COUNT).map(|_| None).collect(),
        }),
        tx: Mutex::new(tx),
        rx: Mutex::new(rx),
        doorbell: Mutex::new(0),
        doorbell_cv: Condvar::new(),
        ready: AtomicBool::new(false),
        events,
    });
    inner.reset_shm(0);
    Ok((CubeDevice { inner: inner.clone() }, CubeHost { inner }, events_rx))
}

impl vfio_user::Device for CubeDevice {
    fn region_info(&self, index: u32) -> RegionInfo {
        match index {
            0 => RegionInfo { size: pci::BAR_REGS_SIZE, readable: true, writable: true, mmap_fd: None },
            1 => RegionInfo { size: pci::BAR_MSIX_SIZE, readable: true, writable: true, mmap_fd: None },
            2 => RegionInfo { size: self.inner.shm.size as u64, readable: true, writable: true, mmap_fd: Some(self.inner.shm.fd.as_raw_fd()) },
            vfio_user::region::CONFIG => RegionInfo { size: CONFIG_SIZE as u64, readable: true, writable: true, mmap_fd: None },
            _ => RegionInfo::default(),
        }
    }

    fn irq_info(&self, index: u32) -> IrqInfo {
        match index {
            vfio_user::irq::INTX => IrqInfo { count: 1, maskable: true, automasked: true },
            vfio_user::irq::MSIX => IrqInfo { count: vector::COUNT as u32, maskable: false, automasked: false },
            // Error and request notifications: QEMU connects them; the device never raises them.
            vfio_user::irq::ERR | vfio_user::irq::REQ => IrqInfo { count: 1, maskable: false, automasked: false },
            _ => IrqInfo::default(),
        }
    }

    fn read(&mut self, region: u32, offset: u64, data: &mut [u8]) -> io::Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let len = data.len() as u64;
        match region {
            0 => {
                // Registers are 32 bits; a narrower access reads part of one.
                let base = offset & !3;
                let value = self.inner.read_reg(base as u32).to_le_bytes();
                let start = (offset - base) as usize;
                let n = data.len().min(4 - start);
                data[..n].copy_from_slice(&value[start..start + n]);
                data[n..].fill(0);
            }
            1 => data.fill(0),
            2 => {
                if offset.checked_add(len).is_none_or(|e| e > self.inner.shm.size as u64) {
                    return Err(io::Error::from_raw_os_error(libc::EINVAL));
                }
                // SAFETY: inside the mapping.
                unsafe { std::ptr::copy_nonoverlapping(self.inner.shm.at(offset).as_ptr(), data.as_mut_ptr(), data.len()) };
            }
            vfio_user::region::CONFIG => {
                let regs = self.inner.regs.lock();
                let mut config = regs.config;
                // Status bit 3: an INTx interrupt is pending (drivers such as
                // uio_pci_generic check it to claim a shared line).
                if regs.irq_status & !regs.irq_mask != 0 {
                    config[0x06] |= 1 << 3;
                }
                let range = offset.checked_add(len).and_then(|end| Some(usize::try_from(offset).ok()?..usize::try_from(end).ok()?));
                match range.and_then(|r| config.get(r)) {
                    Some(src) => data.copy_from_slice(src),
                    None => data.fill(0),
                }
            }
            _ => return Err(io::Error::from_raw_os_error(libc::EINVAL)),
        }
        Ok(())
    }

    fn write(&mut self, region: u32, offset: u64, data: &[u8]) -> io::Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        match region {
            0 => {
                if offset.is_multiple_of(4) && data.len() == 4 {
                    self.inner.write_reg(offset as u32, u32::from_le_bytes(data.try_into().unwrap()));
                } else if offset == reg::DOORBELL as u64 {
                    self.inner.write_reg(reg::DOORBELL, 0);
                }
            }
            1 => {}
            2 => {
                if offset.checked_add(data.len() as u64).is_none_or(|e| e > self.inner.shm.size as u64) {
                    return Err(io::Error::from_raw_os_error(libc::EINVAL));
                }
                // SAFETY: inside the mapping.
                unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), self.inner.shm.at(offset).as_ptr(), data.len()) };
            }
            vfio_user::region::CONFIG => {
                // QEMU emulates the BARs and the MSI-X capability itself; the command register
                // and the interrupt line are kept so reads return what was written.
                let mut guard = self.inner.regs.lock();
                let regs = &mut *guard;
                let was_disabled = regs.config[0x05] & INTX_DISABLE != 0;
                for (i, &byte) in data.iter().enumerate() {
                    let Some(at) = usize::try_from(offset).ok().and_then(|o| o.checked_add(i)) else { break };
                    if matches!(at, 0x04 | 0x05 | 0x3C) {
                        regs.config[at] = byte;
                    }
                }
                // Clearing INTx-disable with an interrupt pending raises it again.
                if was_disabled
                    && regs.config[0x05] & INTX_DISABLE == 0
                    && regs.irq_status & !regs.irq_mask != 0
                    && let Some(fd) = &regs.intx
                {
                    regs.intx_masked = true;
                    signal(fd);
                }
            }
            _ => return Err(io::Error::from_raw_os_error(libc::EINVAL)),
        }
        Ok(())
    }

    fn set_irqs(&mut self, index: u32, start: u32, action: IrqAction) -> io::Result<()> {
        let mut guard = self.inner.regs.lock();
        let regs = &mut *guard;
        match (index, action) {
            (vfio_user::irq::INTX, IrqAction::SetEventFds(mut fds)) => {
                regs.intx = fds.first_mut().and_then(Option::take);
                regs.intx_masked = false;
            }
            (vfio_user::irq::INTX, IrqAction::Mask) => regs.intx_masked = true,
            (vfio_user::irq::INTX, IrqAction::Unmask) => {
                regs.intx_masked = false;
                if regs.irq_status & !regs.irq_mask != 0
                    && let Some(fd) = &regs.intx
                {
                    regs.intx_masked = true;
                    signal(fd);
                }
            }
            (vfio_user::irq::INTX, IrqAction::Trigger(fire)) => {
                if fire.first() == Some(&true)
                    && let Some(fd) = &regs.intx
                {
                    signal(fd);
                }
            }
            (vfio_user::irq::MSIX, IrqAction::SetEventFds(fds)) => {
                if fds.is_empty() {
                    regs.msix.iter_mut().for_each(|v| *v = None);
                }
                for (i, fd) in fds.into_iter().enumerate() {
                    if let Some(slot) = regs.msix.get_mut(start as usize + i) {
                        *slot = fd;
                    }
                }
            }
            (vfio_user::irq::MSIX, IrqAction::Trigger(fire)) => {
                for (i, f) in fire.iter().enumerate() {
                    if let (true, Some(Some(fd))) = (*f, regs.msix.get(start as usize + i)) {
                        signal(fd);
                    }
                }
            }
            (vfio_user::irq::MSIX, _) | (vfio_user::irq::ERR | vfio_user::irq::REQ, _) => {}
            _ => return Err(io::Error::from_raw_os_error(libc::EINVAL)),
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.inner.write_reg(reg::STATUS, 0);
        let mut regs = self.inner.regs.lock();
        regs.irq_mask = 0;
        regs.intx_masked = false;
    }
}

/// The vfio-user server of a device; stopping it (or dropping it) ends its thread and the
/// connection, which lets the device and its shared memory go.
pub struct Server {
    stopping: Arc<AtomicBool>,
    listener: Arc<OwnedFd>,
    conn: Arc<Mutex<Option<OwnedFd>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    pub fn stop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // SAFETY: shutting down sockets this server owns; accept() and recvmsg() return.
        unsafe {
            libc::shutdown(self.listener.as_raw_fd(), libc::SHUT_RDWR);
            if let Some(c) = self.conn.lock().as_ref() {
                libc::shutdown(c.as_raw_fd(), libc::SHUT_RDWR);
            }
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Serves the device on `path` for each QEMU that connects, until stopped.
pub fn serve(path: &Path, mut device: CubeDevice) -> io::Result<Server> {
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    let listener_fd = Arc::new(OwnedFd::from(listener.try_clone()?));
    let stopping = Arc::new(AtomicBool::new(false));
    let conn: Arc<Mutex<Option<OwnedFd>>> = Arc::default();
    let thread = {
        let (stopping, conn) = (stopping.clone(), conn.clone());
        std::thread::Builder::new().name("cube-vfio-user".into()).spawn(move || {
            for sock in listener.incoming() {
                if stopping.load(Ordering::SeqCst) {
                    break;
                }
                match sock {
                    Ok(sock) => {
                        {
                            let mut c = conn.lock();
                            *c = sock.try_clone().ok().map(OwnedFd::from);
                            // A stop() that came between accept and here saw no connection
                            // to shut down: shut it here, so the serving below ends at once.
                            if stopping.load(Ordering::SeqCst) {
                                let _ = sock.shutdown(std::net::Shutdown::Both);
                            }
                        }
                        if let Err(e) = vfio_user::serve(sock, &mut device)
                            && !stopping.load(Ordering::SeqCst)
                        {
                            log::warn!("CUBE device connection ended: {e}");
                        }
                        *conn.lock() = None;
                        vfio_user::Device::reset(&mut device);
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        if !stopping.load(Ordering::SeqCst) {
                            log::warn!("CUBE device listener failed: {e}");
                        }
                        break;
                    }
                }
            }
        })?
    };
    Ok(Server { stopping, listener: listener_fd, conn, thread: Some(thread) })
}

/// Why a message could not be sent.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    #[error("the guest agent is not running")]
    NotReady,
    #[error("the guest agent is not reading its messages")]
    Timeout,
    #[error(transparent)]
    Ring(#[from] RingError),
}

impl CubeHost {
    pub fn layout(&self) -> Layout {
        self.inner.layout
    }

    /// The guest's driver is up.
    pub fn guest_ready(&self) -> bool {
        self.inner.ready.load(Ordering::SeqCst)
    }

    /// The features both sides have.
    pub fn features(&self) -> u64 {
        self.inner.regs.lock().guest_features
    }

    /// Sends a message, waiting up to `timeout` for room in the ring.
    pub fn send(&self, msg: &Message<'_>, timeout: Duration) -> Result<(), SendError> {
        let deadline = Instant::now() + timeout;
        let len = msg.encoded_len();
        loop {
            let result = {
                // Checked with the ring locked: a reset clears `ready` before it takes the
                // lock to empty the ring, so a message is never left in a fresh ring.
                let mut tx = self.inner.tx.lock();
                if !self.guest_ready() {
                    return Err(SendError::NotReady);
                }
                tx.push_with(len as u32, |buf| {
                    msg.encode(buf).expect("sized");
                })
            };
            match result {
                Ok(wake) => {
                    if wake {
                        self.inner.raise(vector::RING);
                    }
                    return Ok(());
                }
                Err(RingError::Full) if Instant::now() < deadline => {
                    // Make sure the guest is awake to drain it.
                    self.inner.raise(vector::RING);
                    std::thread::sleep(Duration::from_micros(200));
                }
                Err(RingError::Full) => return Err(SendError::Timeout),
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Receives the next message into `buf`, waiting up to `timeout`. Spins briefly before
    /// sleeping, since a busy guest sends in bursts.
    pub fn recv(&self, buf: &mut Vec<u8>, timeout: Duration) -> io::Result<Option<usize>> {
        let deadline = Instant::now() + timeout;
        buf.resize(cube_protocol::ring::MAX_RECORD as usize, 0);
        let mut spins = 0;
        loop {
            let seen = *self.inner.doorbell.lock();
            {
                let mut rx = self.inner.rx.lock();
                match rx.pop(buf) {
                    Ok(Some(n)) => return Ok(Some(n)),
                    Ok(None) => {}
                    Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
                }
                if spins < 64 {
                    spins += 1;
                    std::hint::spin_loop();
                    continue;
                }
                if rx.arm_wake().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))? {
                    continue;
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            let mut bell = self.inner.doorbell.lock();
            if *bell == seen {
                self.inner.doorbell_cv.wait_for(&mut bell, deadline - now);
            }
        }
    }

    /// Calls `f` with the first `len` bytes of surface slot `slot`, or returns `None` when
    /// the slot does not exist or is smaller. The guest owns what it wrote there until the
    /// slot is released, but it is still the guest's memory: `f` must treat the bytes as
    /// untrusted and copy what it keeps.
    pub fn with_slot<R>(&self, slot: u32, len: usize, f: impl FnOnce(&[u8]) -> R) -> Option<R> {
        let l = self.inner.layout;
        let base = l.slot_offset(slot)?;
        if len > l.slot_size as usize {
            return None;
        }
        // SAFETY: inside the slot, inside the mapping, which lives as long as `self`.
        let bytes = unsafe { std::slice::from_raw_parts(self.inner.shm.at(base).as_ptr(), len) };
        Some(f(bytes))
    }

    /// Copies `dst.len()` bytes from surface slot `slot` at `offset`.
    pub fn read_slot(&self, slot: u32, offset: usize, dst: &mut [u8]) -> bool {
        let l = self.inner.layout;
        let Some(base) = l.slot_offset(slot) else { return false };
        if offset.checked_add(dst.len()).is_none_or(|end| end > l.slot_size as usize) {
            return false;
        }
        // SAFETY: inside the slot, inside the mapping, which lives as long as `self`. The
        // guest should not write the slot until it is released, but nothing stops it: such a
        // guest only makes the copied bytes wrong, as they are copied and never referenced.
        unsafe { std::ptr::copy_nonoverlapping(self.inner.shm.at(base + offset as u64).as_ptr(), dst.as_mut_ptr(), dst.len()) };
        true
    }

    /// Copies `src` into surface slot `slot`, which the host owns until the guest releases it.
    pub fn write_slot(&self, slot: u32, src: &[u8]) -> bool {
        let l = self.inner.layout;
        let Some(base) = l.slot_offset(slot) else { return false };
        if src.len() > l.slot_size as usize {
            return false;
        }
        // SAFETY: inside the slot, inside the mapping, which lives as long as `self`. The
        // caller waits for the guest to release the slot, but the guest may still read it
        // meanwhile (it then sees a torn frame); nothing here depends on what it does.
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), self.inner.shm.at(base).as_ptr(), src.len()) };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::vfio_user::Device;
    use cube_protocol::features;

    fn reg_read(dev: &mut CubeDevice, offset: u32) -> u32 {
        let mut b = [0u8; 4];
        dev.read(0, offset as u64, &mut b).unwrap();
        u32::from_le_bytes(b)
    }

    fn reg_write(dev: &mut CubeDevice, offset: u32, value: u32) {
        dev.write(0, offset as u64, &value.to_le_bytes()).unwrap();
    }

    fn eventfd() -> OwnedFd {
        unsafe { OwnedFd::from_raw_fd(libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC)) }
    }

    fn eventfd_count(fd: &OwnedFd) -> u64 {
        let mut v = 0u64;
        let n = unsafe { libc::read(fd.as_raw_fd(), (&mut v as *mut u64).cast(), 8) };
        if n == 8 { v } else { 0 }
    }

    #[test]
    fn config_space_identifies_the_device() {
        let (mut dev, _host, _events) = new(pci::SHM_MIN_SIZE, features::ALL).unwrap();
        let mut c = [0u8; 256];
        dev.read(vfio_user::region::CONFIG, 0, &mut c).unwrap();
        assert_eq!(u16::from_le_bytes([c[0], c[1]]), pci::VENDOR_ID);
        assert_eq!(c[0x0B], 0xFF);
        assert_eq!(c[0x34] as usize, MSIX_CAP);
        assert_eq!(c[MSIX_CAP], 0x11);
        assert_eq!(dev.region_info(2).size, pci::SHM_MIN_SIZE);
        assert!(dev.region_info(2).mmap_fd.is_some());
    }

    /// Accesses at the edges, or with offsets that overflow, fail or do nothing; none panics.
    #[test]
    fn edge_accesses() {
        let (mut dev, _host, _events) = new(pci::SHM_MIN_SIZE, features::ALL).unwrap();
        dev.read(2, pci::SHM_MIN_SIZE, &mut []).unwrap();
        dev.write(2, pci::SHM_MIN_SIZE, &[]).unwrap();
        assert!(dev.read(2, pci::SHM_MIN_SIZE, &mut [0]).is_err());
        assert!(dev.read(2, u64::MAX, &mut [0]).is_err());
        let mut b = [1u8; 4];
        dev.read(vfio_user::region::CONFIG, u64::MAX - 1, &mut b).unwrap();
        assert_eq!(b, [0; 4]);
        dev.write(vfio_user::region::CONFIG, u64::MAX - 1, &[1, 2, 3, 4]).unwrap();
    }

    /// The guest's view, through the vfio-user regions, against the host API.
    #[test]
    fn guest_and_host_talk() {
        let (mut dev, host, events) = new(pci::SHM_MIN_SIZE, features::ALL).unwrap();
        assert_eq!(reg_read(&mut dev, reg::MAGIC), pci::REGS_MAGIC);
        assert_eq!(reg_read(&mut dev, reg::SHM_SIZE_LO) as u64, pci::SHM_MIN_SIZE);
        assert!(matches!(host.send(&Message::QueryInfo, Duration::ZERO), Err(SendError::NotReady)));

        // The guest maps the shared memory: here, the host's own mapping.
        let mut header = vec![0u8; cube_protocol::layout::HEADER_BYTES];
        dev.read(2, 0, &mut header).unwrap();
        let shm = ShmHeader::read(&header, pci::SHM_MIN_SIZE).unwrap();
        let base = host.inner.shm.base;
        let (mut g_rx, mut g_tx) = unsafe {
            (
                Consumer::new(NonNull::new_unchecked(base.as_ptr().add(shm.layout.h2g_offset as usize)), shm.layout.ring_capacity),
                Producer::new(NonNull::new_unchecked(base.as_ptr().add(shm.layout.g2h_offset as usize)), shm.layout.ring_capacity),
            )
        };

        reg_write(&mut dev, reg::GUEST_FEATURES_LO, (features::CLIPBOARD | (1 << 31)) as u32);
        reg_write(&mut dev, reg::STATUS, status::ACKNOWLEDGE | status::DRIVER_OK);
        assert_eq!(events.try_recv(), Ok(CubeEvent::GuestReady { features: features::CLIPBOARD }));

        // MSI-X: the guest sleeps on the ring, the host's message wakes it.
        let msix = eventfd();
        dev.set_irqs(vfio_user::irq::MSIX, vector::RING as u32, IrqAction::SetEventFds(vec![Some(msix.try_clone().unwrap())])).unwrap();
        assert!(!g_rx.arm_wake().unwrap());
        host.send(&Message::ClipboardText { text: "from host" }, Duration::from_secs(1)).unwrap();
        assert_eq!(eventfd_count(&msix), 1);
        let mut buf = vec![0u8; 4096];
        let n = g_rx.pop(&mut buf).unwrap().unwrap();
        assert_eq!(Message::decode(&buf[..n]), Ok(Message::ClipboardText { text: "from host" }));

        // The guest sends and rings the doorbell; the host wakes.
        let receiver = {
            let host = host.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let n = host.recv(&mut buf, Duration::from_secs(5)).unwrap().unwrap();
                Message::decode(&buf[..n]).map(|m| m == Message::Heartbeat { seq: 1, uptime_ms: 2 }).unwrap()
            })
        };
        std::thread::sleep(Duration::from_millis(50));
        let msg = Message::Heartbeat { seq: 1, uptime_ms: 2 }.to_vec();
        if g_tx.push(&msg).unwrap() {
            reg_write(&mut dev, reg::DOORBELL, 1);
        }
        assert!(receiver.join().unwrap());

        // A reset clears everything and bumps the generation.
        reg_write(&mut dev, reg::STATUS, 0);
        assert_eq!(events.try_recv(), Ok(CubeEvent::GuestReset));
        assert_eq!(reg_read(&mut dev, reg::GENERATION), 1);
        assert!(!host.guest_ready());
    }

    #[test]
    fn intx_is_automasked() {
        let (mut dev, host, _events) = new(pci::SHM_MIN_SIZE, features::ALL).unwrap();
        let intx = eventfd();
        dev.set_irqs(vfio_user::irq::INTX, 0, IrqAction::SetEventFds(vec![Some(intx.try_clone().unwrap())])).unwrap();
        host.inner.raise(vector::RING);
        host.inner.raise(vector::CONFIG);
        assert_eq!(eventfd_count(&intx), 1, "masked after the first");
        assert_eq!(reg_read(&mut dev, reg::IRQ_STATUS), 0b11);
        assert_eq!(reg_read(&mut dev, reg::IRQ_STATUS), 0, "read clears");
        dev.set_irqs(vfio_user::irq::INTX, 0, IrqAction::Unmask).unwrap();
        assert_eq!(eventfd_count(&intx), 0, "nothing pending");
        host.inner.raise(vector::RING);
        assert_eq!(eventfd_count(&intx), 1);
    }
}
