//! The guest's end of the CUBE device: bring-up, and messages through the rings.

use cube_protocol::layout::{HEADER_BYTES, ShmHeader};
use cube_protocol::pci::{REGS_MAGIC, reg, status};
use cube_protocol::ring::{Consumer, MAX_RECORD, Producer, RingError};
use cube_protocol::{Message, PROTOCOL_VERSION, compatible, features, version_major, version_minor};
use std::io;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

/// How the agent reaches the device on one operating system.
pub trait Transport: Send {
    fn read_reg(&self, offset: u32) -> u32;
    fn write_reg(&self, offset: u32, value: u32);
    /// A 64-bit value kept in two registers: the low half at `lo`, the high half after it.
    fn read_reg64(&self, lo: u32) -> u64 {
        self.read_reg(lo) as u64 | (self.read_reg(lo + 4) as u64) << 32
    }
    /// The shared memory, mapped: its address and size.
    fn shm(&self) -> (NonNull<u8>, usize);
    /// Waits for an interrupt (or `timeout`). Spurious wake-ups are fine.
    fn wait_interrupt(&self, timeout: Duration) -> io::Result<()>;
}

/// The device, up and negotiated.
pub struct Link {
    tx: Producer,
    rx: Consumer,
    pub header: ShmHeader,
    /// The features both sides have.
    pub features: u64,
    buf: Vec<u8>,
    /// Keeps the shared memory mapped: declared after the rings that point into it, so it is
    /// dropped after them.
    transport: Box<dyn Transport>,
}

fn other(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

impl Link {
    /// Resets the device, negotiates `wanted` features and maps the rings.
    pub fn open(transport: Box<dyn Transport>, wanted: u64) -> io::Result<Self> {
        let t = &transport;
        if t.read_reg(reg::MAGIC) != REGS_MAGIC {
            return Err(other("the device does not answer as a CUBE device"));
        }
        let version = t.read_reg(reg::VERSION);
        if !compatible(version, PROTOCOL_VERSION) {
            return Err(other(format!(
                "the host speaks CUBE {}.{}; this agent speaks {}.{}",
                version_major(version),
                version_minor(version),
                version_major(PROTOCOL_VERSION),
                version_minor(PROTOCOL_VERSION)
            )));
        }
        t.write_reg(reg::STATUS, 0);
        t.write_reg(reg::STATUS, status::ACKNOWLEDGE);
        let host = t.read_reg64(reg::HOST_FEATURES_LO);
        let features = host & wanted & features::ALL;
        t.write_reg(reg::GUEST_FEATURES_LO, features as u32);
        t.write_reg(reg::GUEST_FEATURES_HI, (features >> 32) as u32);

        let (base, size) = t.shm();
        let bar_size = t.read_reg64(reg::SHM_SIZE_LO);
        if (size as u64) < bar_size || size < HEADER_BYTES {
            return Err(other("the shared memory mapping is smaller than the BAR"));
        }
        if !(base.as_ptr() as usize).is_multiple_of(64) {
            return Err(other("the shared memory mapping is not aligned"));
        }
        // Copied out once: the host could change the header while it is checked.
        let mut header_bytes = [0u8; HEADER_BYTES];
        // SAFETY: the transport maps `size` >= HEADER_BYTES bytes.
        unsafe { std::ptr::copy_nonoverlapping(base.as_ptr(), header_bytes.as_mut_ptr(), HEADER_BYTES) };
        let header = ShmHeader::read(&header_bytes, bar_size).map_err(|e| other(e.to_string()))?;
        let l = header.layout;
        // SAFETY: the header was validated against the BAR size; the guest is the only
        // producer of g2h and the only consumer of h2g.
        let (tx, rx) = unsafe {
            (
                Producer::new(NonNull::new_unchecked(base.as_ptr().add(l.g2h_offset as usize)), l.ring_capacity),
                Consumer::new(NonNull::new_unchecked(base.as_ptr().add(l.h2g_offset as usize)), l.ring_capacity),
            )
        };
        t.write_reg(reg::STATUS, status::ACKNOWLEDGE | status::DRIVER_OK);
        Ok(Self { tx, rx, header, features, buf: vec![0; MAX_RECORD as usize], transport })
    }

    /// Sends a message, waiting up to a second for room. The error says what went wrong:
    /// `InvalidInput` for a message too large for the ring (nothing was sent; the link is
    /// fine), `TimedOut` when the host did not make room in time, `InvalidData` when the ring
    /// is corrupt (the link must be reopened).
    pub fn send(&mut self, msg: &Message<'_>) -> io::Result<()> {
        let len = msg.encoded_len();
        if len > MAX_RECORD as usize {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("a {len}-byte message does not fit the ring")));
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match self.tx.push_with(len as u32, |buf| {
                // The slice is exactly `len` long, which is what encoding needs.
                let _ = msg.encode(buf);
            }) {
                Ok(wake) => {
                    if wake {
                        self.transport.write_reg(reg::DOORBELL, 1);
                    }
                    return Ok(());
                }
                Err(RingError::Full) if Instant::now() < deadline => {
                    self.transport.write_reg(reg::DOORBELL, 1);
                    std::thread::sleep(Duration::from_micros(500));
                }
                Err(RingError::Full) => return Err(io::Error::new(io::ErrorKind::TimedOut, "the host does not read its ring")),
                Err(e) => return Err(ring_error(e)),
            }
        }
    }

    /// Receives the next message's bytes, waiting up to `timeout`.
    pub fn recv(&mut self, timeout: Duration) -> io::Result<Option<&[u8]>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(n) = self.rx.pop(&mut self.buf).map_err(ring_error)? {
                return Ok(Some(&self.buf[..n]));
            }
            if self.rx.arm_wake().map_err(ring_error)? {
                continue;
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            // The transport clears the cause of an INTx interrupt itself (the Windows driver
            // in its interrupt handler, which must see it first).
            self.transport.wait_interrupt(deadline - now)?;
        }
    }

    /// A slot's first `len` bytes, for reading frames the host wrote.
    pub fn read_slot(&self, slot: u32, len: usize) -> Option<Vec<u8>> {
        let l = self.header.layout;
        let offset = l.slot_offset(slot)?;
        let (base, size) = self.transport.shm();
        if len as u64 > l.slot_size || offset.checked_add(len as u64)? > size as u64 {
            return None;
        }
        let mut out = vec![0u8; len];
        // SAFETY: inside the validated slot and the mapping, owned by the host until released.
        unsafe { std::ptr::copy_nonoverlapping(base.as_ptr().add(offset as usize), out.as_mut_ptr(), len) };
        Some(out)
    }

    /// Checks that the device is still the one this link was opened on: it answers, the host
    /// did not reset it (a new generation), and it still counts the driver as ready (a host
    /// that restarted, or a machine reset, clears that).
    pub fn check(&self) -> io::Result<()> {
        let t = &self.transport;
        if t.read_reg(reg::MAGIC) != REGS_MAGIC {
            return Err(other("the device stopped answering"));
        }
        if t.read_reg(reg::GENERATION) != self.header.generation {
            return Err(other("the host reset the device"));
        }
        if t.read_reg(reg::STATUS) & status::DRIVER_OK == 0 {
            return Err(other("the host no longer counts this driver as ready"));
        }
        Ok(())
    }

    /// Tells the host the agent is going away (by resetting the device).
    pub fn close(self) {
        self.transport.write_reg(reg::STATUS, 0);
    }
}

fn ring_error(e: RingError) -> io::Error {
    let kind = match e {
        RingError::TooLarge | RingError::BufferTooSmall(_) => io::ErrorKind::InvalidInput,
        RingError::Full => io::ErrorKind::WouldBlock,
        RingError::Corrupt => io::ErrorKind::InvalidData,
    };
    io::Error::new(kind, e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cube_protocol::layout::Layout;
    use cube_protocol::pci::SHM_MIN_SIZE;
    use std::sync::Mutex;

    /// The device as the host would present it, in memory.
    struct Fake {
        base: NonNull<u8>,
        regs: Mutex<[u32; 16]>,
    }

    unsafe impl Send for Fake {}

    impl Transport for Fake {
        fn read_reg(&self, offset: u32) -> u32 {
            match offset {
                reg::MAGIC => REGS_MAGIC,
                reg::VERSION => PROTOCOL_VERSION,
                reg::HOST_FEATURES_LO => features::CLIPBOARD as u32 | features::POWER as u32,
                reg::SHM_SIZE_LO => SHM_MIN_SIZE as u32,
                o => self.regs.lock().unwrap()[o as usize / 4],
            }
        }
        fn write_reg(&self, offset: u32, value: u32) {
            self.regs.lock().unwrap()[offset as usize / 4] = value;
        }
        fn shm(&self) -> (NonNull<u8>, usize) {
            (self.base, SHM_MIN_SIZE as usize)
        }
        fn wait_interrupt(&self, timeout: Duration) -> io::Result<()> {
            std::thread::sleep(timeout.min(Duration::from_millis(1)));
            Ok(())
        }
    }

    #[test]
    fn bring_up_and_exchange() {
        // 64-byte aligned memory for the rings.
        let mut mem = vec![0u8; SHM_MIN_SIZE as usize + 64];
        let pad = mem.as_ptr().align_offset(64);
        let base = NonNull::new(unsafe { mem.as_mut_ptr().add(pad) }).unwrap();
        let layout = Layout::for_size(SHM_MIN_SIZE).unwrap();
        let header = ShmHeader { version: PROTOCOL_VERSION, generation: 0, layout };
        header.write(unsafe { std::slice::from_raw_parts_mut(base.as_ptr(), HEADER_BYTES) });
        let fake = Fake { base, regs: Mutex::new([0; 16]) };
        let mut link = Link::open(Box::new(fake), features::ALL).unwrap();
        assert_eq!(link.features, features::CLIPBOARD | features::POWER);

        // The host's side of the rings, on the same memory.
        let (mut host_rx, mut host_tx) = unsafe {
            (
                Consumer::new(NonNull::new_unchecked(base.as_ptr().add(layout.g2h_offset as usize)), layout.ring_capacity),
                Producer::new(NonNull::new_unchecked(base.as_ptr().add(layout.h2g_offset as usize)), layout.ring_capacity),
            )
        };
        link.send(&Message::Heartbeat { seq: 1, uptime_ms: 5 }).unwrap();
        let mut buf = vec![0u8; 1024];
        let n = host_rx.pop(&mut buf).unwrap().unwrap();
        assert_eq!(Message::decode(&buf[..n]).unwrap(), Message::Heartbeat { seq: 1, uptime_ms: 5 });
        assert_eq!(link.recv(Duration::from_millis(5)).unwrap(), None);
        host_tx.push(&Message::QueryInfo.to_vec()).unwrap();
        let got = link.recv(Duration::from_millis(5)).unwrap().unwrap().to_vec();
        assert_eq!(Message::decode(&got).unwrap(), Message::QueryInfo);

        // Too large for the ring: refused, and the link goes on.
        let huge = "x".repeat(MAX_RECORD as usize);
        assert_eq!(link.send(&Message::ClipboardText { text: &huge }).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        link.send(&Message::Heartbeat { seq: 2, uptime_ms: 6 }).unwrap();
        assert!(host_rx.pop(&mut buf).unwrap().is_some());

        // The device as it was opened; then reset by the host.
        link.check().unwrap();
        link.transport.write_reg(reg::GENERATION, 1);
        assert!(link.check().is_err());

        // A host that scribbles over its ring: an error, not a hang or a crash.
        let head = unsafe { base.as_ptr().add(layout.h2g_offset as usize) };
        unsafe { std::ptr::write_volatile(head as *mut u32, u32::MAX) };
        assert_eq!(link.recv(Duration::from_millis(5)).unwrap_err().kind(), io::ErrorKind::InvalidData);
        drop(mem);
    }
}
