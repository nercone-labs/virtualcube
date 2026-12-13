//! The guest's end of the CUBE device: bring-up, and messages through the rings.

use cube_protocol::layout::ShmHeader;
use cube_protocol::pci::{REGS_MAGIC, reg, status};
use cube_protocol::ring::{Consumer, MAX_RECORD, Producer, RingError};
use cube_protocol::{Message, PROTOCOL_VERSION, compatible, features};
use std::io;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

/// How the agent reaches the device on one operating system.
pub trait Transport: Send {
    fn read_reg(&self, offset: u32) -> u32;
    fn write_reg(&self, offset: u32, value: u32);
    /// The shared memory, mapped: its address and size.
    fn shm(&self) -> (NonNull<u8>, usize);
    /// Waits for an interrupt (or `timeout`). Spurious wake-ups are fine.
    fn wait_interrupt(&self, timeout: Duration) -> io::Result<()>;
}

/// The device, up and negotiated.
pub struct Link {
    transport: Box<dyn Transport>,
    tx: Producer,
    rx: Consumer,
    pub header: ShmHeader,
    /// The features both sides have.
    pub features: u64,
    buf: Vec<u8>,
}

// The rings point into the mapping the transport keeps alive.
unsafe impl Send for Link {}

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
                version >> 16,
                version & 0xFFFF,
                PROTOCOL_VERSION >> 16,
                PROTOCOL_VERSION & 0xFFFF
            )));
        }
        t.write_reg(reg::STATUS, 0);
        t.write_reg(reg::STATUS, status::ACKNOWLEDGE);
        let host = t.read_reg(reg::HOST_FEATURES_LO) as u64 | (t.read_reg(reg::HOST_FEATURES_HI) as u64) << 32;
        let features = host & wanted & features::ALL;
        t.write_reg(reg::GUEST_FEATURES_LO, features as u32);
        t.write_reg(reg::GUEST_FEATURES_HI, (features >> 32) as u32);

        let (base, size) = t.shm();
        let bar_size = t.read_reg(reg::SHM_SIZE_LO) as u64 | (t.read_reg(reg::SHM_SIZE_HI) as u64) << 32;
        if (size as u64) < bar_size {
            return Err(other("the shared memory mapping is smaller than the BAR"));
        }
        // SAFETY: the transport maps `size` bytes.
        let header_bytes = unsafe { std::slice::from_raw_parts(base.as_ptr(), cube_protocol::layout::HEADER_BYTES) };
        let header = ShmHeader::read(header_bytes, bar_size).map_err(|e| other(e.to_string()))?;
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
        Ok(Self { transport, tx, rx, header, features, buf: vec![0; MAX_RECORD as usize] })
    }

    /// Sends a message, waiting up to a second for room.
    pub fn send(&mut self, msg: &Message<'_>) -> io::Result<()> {
        let len = msg.encoded_len() as u32;
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match self.tx.push_with(len, |buf| {
                msg.encode(buf).expect("sized");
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
                Err(e) => return Err(other(e.to_string())),
            }
        }
    }

    /// Receives the next message's bytes, waiting up to `timeout`.
    pub fn recv(&mut self, timeout: Duration) -> io::Result<Option<&[u8]>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(n) = self.rx.pop(&mut self.buf).map_err(|e| other(e.to_string()))? {
                return Ok(Some(&self.buf[..n]));
            }
            if self.rx.arm_wake().map_err(|e| other(e.to_string()))? {
                continue;
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            self.transport.wait_interrupt(deadline - now)?;
            // Clear the INTx status; harmless with MSI-X.
            let _ = self.transport.read_reg(reg::IRQ_STATUS);
        }
    }

    /// A slot's bytes, for reading frames the host wrote.
    pub fn read_slot(&self, slot: u32, len: usize) -> Option<Vec<u8>> {
        let l = self.header.layout;
        let offset = l.slot_offset(slot)?;
        if len as u64 > l.slot_size {
            return None;
        }
        let (base, _) = self.transport.shm();
        let mut out = vec![0u8; len];
        // SAFETY: inside the validated slot, owned by the host until released.
        unsafe { std::ptr::copy_nonoverlapping(base.as_ptr().add(offset as usize), out.as_mut_ptr(), len) };
        Some(out)
    }

    /// Whether the host reset the device since this link was opened.
    pub fn generation_changed(&self) -> bool {
        self.transport.read_reg(reg::GENERATION) != self.header.generation
    }

    pub fn close(self) {
        self.transport.write_reg(reg::STATUS, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cube_protocol::layout::{HEADER_BYTES, Layout};
    use cube_protocol::pci::SHM_MIN_SIZE;
    use std::sync::{Arc, Mutex};

    /// The device as the host would present it, in memory.
    struct Fake {
        mem: Arc<Mutex<Vec<u8>>>,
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
        let fake = Fake { mem: Arc::new(Mutex::new(Vec::new())), base, regs: Mutex::new([0; 16]) };
        let _ = &fake.mem;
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
        drop(mem);
    }
}
