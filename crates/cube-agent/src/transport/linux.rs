//! The CUBE device on Linux, without a kernel module of its own: the BARs are mapped through
//! sysfs (`resource0`, `resource2`), and interrupts come through `uio_pci_generic` when it
//! is available (else the agent polls).

use crate::link::Transport;
use cube_protocol::pci;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::time::Duration;

const SYSFS_PCI: &str = "/sys/bus/pci/devices";

/// The sysfs directory of the CUBE device.
pub fn find_device() -> Option<PathBuf> {
    let read_id = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|s| u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok());
    std::fs::read_dir(SYSFS_PCI)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|d| read_id(d.join("vendor")) == Some(pci::VENDOR_ID) && read_id(d.join("device")) == Some(pci::DEVICE_ID))
}

/// A BAR mapped through its sysfs resource file, unmapped when dropped.
struct Map {
    ptr: NonNull<u8>,
    len: usize,
    _file: File,
}

// SAFETY: the mapping is plain memory (or device registers), usable from any thread.
unsafe impl Send for Map {}

impl Map {
    fn new(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        let len = usize::try_from(file.metadata()?.len()).map_err(io::Error::other)?;
        if len == 0 {
            return Err(io::Error::other(format!("{}: the BAR is empty", path.display())));
        }
        // SAFETY: mapping a sysfs resource file of `len` bytes.
        let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::other(format!("{}: {}", path.display(), io::Error::last_os_error())));
        }
        let ptr = NonNull::new(ptr.cast()).ok_or_else(|| io::Error::other(format!("{}: mapped at address zero", path.display())))?;
        Ok(Self { ptr, len, _file: file })
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: mapped in `new`.
        unsafe { libc::munmap(self.ptr.as_ptr().cast(), self.len) };
    }
}

pub struct LinuxTransport {
    regs: Map,
    shm: Map,
    /// `/dev/uioN`, whose reads block until the next interrupt, and the device's
    /// configuration space, through which INTx is unmasked after each.
    uio: Option<(File, File)>,
}

/// Binds the device to `uio_pci_generic` and returns its `/dev/uioN` and its configuration
/// space.
fn bind_uio(dev: &Path) -> io::Result<(File, File)> {
    let name = dev.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
    let driver = std::fs::read_link(dev.join("driver")).ok().and_then(|p| p.file_name()?.to_str().map(str::to_owned));
    if driver.as_deref() != Some("uio_pci_generic") {
        let _ = std::process::Command::new("modprobe").arg("uio_pci_generic").stderr(std::process::Stdio::null()).status();
        let write = |path: PathBuf, value: &str| std::fs::write(&path, value).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())));
        write(dev.join("driver_override"), "uio_pci_generic")?;
        if driver.is_some() {
            write(dev.join("driver/unbind"), &name)?;
        }
        write("/sys/bus/pci/drivers_probe".into(), &name)?;
    }
    // The uio node appears shortly after the driver binds.
    let mut node = None;
    for _ in 0..50 {
        if let Some(uio) = std::fs::read_dir(dev.join("uio")).ok().and_then(|d| d.flatten().next()) {
            let path = Path::new("/dev").join(uio.file_name());
            if path.exists() {
                node = Some(path);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let node = node.ok_or_else(|| io::Error::other("no uio node"))?;
    let f = OpenOptions::new().read(true).open(&node)?;
    let config = OpenOptions::new().read(true).write(true).open(dev.join("config"))?;
    unmask_intx(&config)?;
    Ok((f, config))
}

/// uio_pci_generic masks INTx (the command register's INTx-disable bit) when one fires; the
/// user unmasks it through the configuration space.
fn unmask_intx(config: &File) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    let mut cmd = [0u8; 2];
    config.read_exact_at(&mut cmd, 4)?;
    let value = u16::from_le_bytes(cmd) & !(1 << 10);
    config.write_all_at(&value.to_le_bytes(), 4)
}

impl LinuxTransport {
    pub fn open() -> io::Result<Self> {
        let dev = find_device().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no CUBE device: is this a VirtualCUBE guest?"))?;
        // Memory decoding must be on; a bound driver would do this.
        let _ = std::fs::write(dev.join("enable"), "1");
        let uio = match bind_uio(&dev) {
            Ok(f) => Some(f),
            Err(e) => {
                log::warn!("no interrupts (uio_pci_generic: {e}); polling instead");
                None
            }
        };
        let regs = Map::new(&dev.join(format!("resource{}", pci::BAR_REGS)))?;
        let shm = Map::new(&dev.join(format!("resource{}", pci::BAR_SHM)))?;
        if regs.len < pci::BAR_REGS_SIZE as usize {
            return Err(io::Error::other("register BAR is too small"));
        }
        Ok(Self { regs, shm, uio })
    }
}

impl Transport for LinuxTransport {
    fn read_reg(&self, offset: u32) -> u32 {
        debug_assert!(offset.is_multiple_of(4) && (offset as u64) < pci::BAR_REGS_SIZE);
        // SAFETY: an aligned register inside BAR0, which `open` checked is large enough.
        unsafe { std::ptr::read_volatile(self.regs.ptr.as_ptr().add(offset as usize) as *const u32) }
    }

    fn write_reg(&self, offset: u32, value: u32) {
        debug_assert!(offset.is_multiple_of(4) && (offset as u64) < pci::BAR_REGS_SIZE);
        // SAFETY: an aligned register inside BAR0, which `open` checked is large enough.
        unsafe { std::ptr::write_volatile(self.regs.ptr.as_ptr().add(offset as usize) as *mut u32, value) }
    }

    fn shm(&self) -> (NonNull<u8>, usize) {
        (self.shm.ptr, self.shm.len)
    }

    fn wait_interrupt(&self, timeout: Duration) -> io::Result<()> {
        let Some((uio, config)) = &self.uio else {
            // Often enough for the clipboard and the display size, which is all a Linux guest
            // uses the device for; each round reads a register, which costs the host a trap.
            std::thread::sleep(timeout.min(Duration::from_millis(10)));
            // Without a driver nobody takes the INTx line; clear its cause all the same, so
            // the device does not keep it raised.
            let _ = self.read_reg(pci::reg::IRQ_STATUS);
            return Ok(());
        };
        let mut pfd = libc::pollfd { fd: uio.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // Rounded up: a timeout under a millisecond must not become a poll that returns at
        // once, which would spin until the caller's deadline.
        let millis = timeout.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32;
        // SAFETY: one pollfd.
        let n = unsafe { libc::poll(&mut pfd, 1, millis) };
        if n < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::Interrupted { Ok(()) } else { Err(e) };
        }
        if n > 0 {
            if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                return Err(io::Error::other("the uio device went away"));
            }
            let mut count = [0u8; 4];
            let mut f = uio;
            f.read_exact(&mut count)?;
            // Clear the cause first (the device lowers the line), then unmask for the next.
            let _ = self.read_reg(pci::reg::IRQ_STATUS);
            unmask_intx(config)?;
        }
        Ok(())
    }
}
