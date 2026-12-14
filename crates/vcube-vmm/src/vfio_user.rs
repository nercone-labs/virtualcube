//! A vfio-user server: a PCI device implemented in this process, which QEMU's
//! `vfio-user-pci` plugs into the guest over a Unix socket.
//!
//! The protocol is QEMU's `docs/interop/vfio-user.rst`: VFIO's ioctls as messages. QEMU
//! sends commands (the device's regions and interrupts, reads and writes of registers);
//! regions the server hands a file descriptor for (the CUBE device's shared memory) are
//! mapped straight into the guest, so their accesses never reach the server.

use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;

/// Commands.
mod cmd {
    pub const VERSION: u16 = 1;
    pub const DMA_MAP: u16 = 2;
    pub const DMA_UNMAP: u16 = 3;
    pub const DEVICE_GET_INFO: u16 = 4;
    pub const DEVICE_GET_REGION_INFO: u16 = 5;
    pub const DEVICE_GET_IRQ_INFO: u16 = 7;
    pub const DEVICE_SET_IRQS: u16 = 8;
    pub const REGION_READ: u16 = 9;
    pub const REGION_WRITE: u16 = 10;
    pub const DEVICE_RESET: u16 = 13;
}

const HEADER: usize = 16;
const FLAG_REPLY: u32 = 1;
const FLAG_NO_REPLY: u32 = 1 << 4;
const FLAG_ERROR: u32 = 1 << 5;
/// The largest region read or write. A message may be up to 64 bytes longer: its header
/// and the access's own.
const MAX_MESSAGE: usize = 1 << 20;
const MAX_FDS: usize = 16;

/// VFIO's region indexes of a PCI device.
pub mod region {
    pub const BAR0: u32 = 0;
    pub const CONFIG: u32 = 7;
    /// BARs 0-5, the ROM, the configuration space and VGA.
    pub const COUNT: u32 = 9;
}

/// VFIO's interrupt indexes of a PCI device.
pub mod irq {
    pub const INTX: u32 = 0;
    pub const MSI: u32 = 1;
    pub const MSIX: u32 = 2;
    pub const ERR: u32 = 3;
    pub const REQ: u32 = 4;
    pub const COUNT: u32 = 5;
}

const REGION_FLAG_READ: u32 = 1;
const REGION_FLAG_WRITE: u32 = 2;
const REGION_FLAG_MMAP: u32 = 4;
const IRQ_INFO_EVENTFD: u32 = 1;
const IRQ_INFO_MASKABLE: u32 = 2;
const IRQ_INFO_AUTOMASKED: u32 = 4;
const IRQ_INFO_NORESIZE: u32 = 8;
const IRQ_SET_DATA_NONE: u32 = 1;
const IRQ_SET_DATA_BOOL: u32 = 2;
const IRQ_SET_DATA_EVENTFD: u32 = 4;
const IRQ_SET_ACTION_MASK: u32 = 8;
const IRQ_SET_ACTION_UNMASK: u32 = 16;
const IRQ_SET_ACTION_TRIGGER: u32 = 32;
const DEVICE_FLAGS_RESET: u32 = 1;
const DEVICE_FLAGS_PCI: u32 = 2;

/// A region of the device, as VFIO describes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct RegionInfo {
    pub size: u64,
    pub readable: bool,
    pub writable: bool,
    /// A descriptor to map the region from (at offset 0), so the guest accesses it directly.
    pub mmap_fd: Option<RawFd>,
}

/// An interrupt index, as VFIO describes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct IrqInfo {
    pub count: u32,
    pub maskable: bool,
    pub automasked: bool,
}

/// What [`Device::set_irqs`] is asked to do.
#[derive(Debug)]
pub enum IrqAction {
    /// Signal these eventfds when the vectors `start..start + fds.len()` fire; `None`
    /// disconnects a vector.
    SetEventFds(Vec<Option<OwnedFd>>),
    /// Fire the vectors now (when the bool is true).
    Trigger(Vec<bool>),
    Mask,
    Unmask,
}

/// A PCI device served over vfio-user.
pub trait Device: Send {
    fn region_info(&self, index: u32) -> RegionInfo;
    fn irq_info(&self, index: u32) -> IrqInfo;
    /// Reads `data.len()` bytes of a region at `offset`.
    fn read(&mut self, region: u32, offset: u64, data: &mut [u8]) -> io::Result<()>;
    fn write(&mut self, region: u32, offset: u64, data: &[u8]) -> io::Result<()>;
    fn set_irqs(&mut self, index: u32, start: u32, action: IrqAction) -> io::Result<()>;
    fn reset(&mut self);
}

struct Request {
    id: u16,
    command: u16,
    flags: u32,
    body: Vec<u8>,
    fds: Vec<OwnedFd>,
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

fn le_u32(b: &[u8], at: usize) -> io::Result<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())).ok_or_else(|| invalid("message too short"))
}

fn le_u64(b: &[u8], at: usize) -> io::Result<u64> {
    b.get(at..at + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap())).ok_or_else(|| invalid("message too short"))
}

/// Receives the header with any descriptors attached, then the rest of the message.
fn receive(sock: &mut UnixStream) -> io::Result<Option<Request>> {
    let mut header = [0u8; HEADER];
    let mut fds = Vec::new();
    let mut got = 0;
    while got < HEADER {
        let mut cmsg = [0u8; 256];
        let mut iov = libc::iovec { iov_base: header[got..].as_mut_ptr().cast(), iov_len: HEADER - got };
        // SAFETY: msghdr points at live buffers for the duration of the call.
        let n = unsafe {
            let mut msg: libc::msghdr = std::mem::zeroed();
            msg.msg_iov = &mut iov;
            msg.msg_iovlen = 1;
            msg.msg_control = cmsg.as_mut_ptr().cast();
            msg.msg_controllen = cmsg.len() as _;
            let n = libc::recvmsg(sock.as_raw_fd(), &mut msg, libc::MSG_CMSG_CLOEXEC);
            if n > 0 {
                let mut c = libc::CMSG_FIRSTHDR(&msg);
                while !c.is_null() {
                    if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                        let len = (*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize;
                        let data = libc::CMSG_DATA(c) as *const RawFd;
                        for i in 0..len / std::mem::size_of::<RawFd>() {
                            fds.push(OwnedFd::from_raw_fd(std::ptr::read_unaligned(data.add(i))));
                        }
                    }
                    c = libc::CMSG_NXTHDR(&msg, c);
                }
            }
            n
        };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if n == 0 {
            return if got == 0 { Ok(None) } else { Err(io::ErrorKind::UnexpectedEof.into()) };
        }
        got += n as usize;
    }
    let size = le_u32(&header, 4)? as usize;
    if !(HEADER..=MAX_MESSAGE + 64).contains(&size) || fds.len() > MAX_FDS {
        return Err(invalid("bad message size"));
    }
    let mut body = vec![0u8; size - HEADER];
    sock.read_exact(&mut body)?;
    Ok(Some(Request {
        id: u16::from_le_bytes([header[0], header[1]]),
        command: u16::from_le_bytes([header[2], header[3]]),
        flags: le_u32(&header, 8)?,
        body,
        fds,
    }))
}

fn send(sock: &mut UnixStream, id: u16, command: u16, error: Option<i32>, body: &[u8], fd: Option<RawFd>) -> io::Result<()> {
    let mut msg = Vec::with_capacity(HEADER + body.len());
    msg.extend_from_slice(&id.to_le_bytes());
    msg.extend_from_slice(&command.to_le_bytes());
    msg.extend_from_slice(&((HEADER + body.len()) as u32).to_le_bytes());
    let flags = FLAG_REPLY | if error.is_some() { FLAG_ERROR } else { 0 };
    msg.extend_from_slice(&flags.to_le_bytes());
    msg.extend_from_slice(&(error.unwrap_or(0) as u32).to_le_bytes());
    msg.extend_from_slice(body);
    let Some(fd) = fd else { return sock.write_all(&msg) };
    // SAFETY: the buffers live across the call; the control message carries one descriptor.
    let sent = unsafe {
        let mut cmsg = [0u8; 64];
        let mut iov = libc::iovec { iov_base: msg.as_ptr() as *mut _, iov_len: msg.len() };
        let mut hdr: libc::msghdr = std::mem::zeroed();
        hdr.msg_iov = &mut iov;
        hdr.msg_iovlen = 1;
        hdr.msg_control = cmsg.as_mut_ptr().cast();
        hdr.msg_controllen = libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as u32) as _;
        let c = libc::CMSG_FIRSTHDR(&hdr);
        (*c).cmsg_level = libc::SOL_SOCKET;
        (*c).cmsg_type = libc::SCM_RIGHTS;
        (*c).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(c) as *mut RawFd, fd);
        libc::sendmsg(sock.as_raw_fd(), &hdr, libc::MSG_NOSIGNAL)
    };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    // The descriptor went with the first bytes; send what the socket did not take.
    if (sent as usize) < msg.len() {
        sock.write_all(&msg[sent as usize..])?;
    }
    Ok(())
}

/// The capabilities the server announces in its version reply.
const CAPABILITIES: &str = r#"{"capabilities":{"max_msg_fds":16,"max_data_xfer_size":1048576,"pgsizes":4096,"max_dma_maps":65535}}"#;

/// Serves `device` on one connection until QEMU closes it.
pub fn serve(mut sock: UnixStream, device: &mut dyn Device) -> io::Result<()> {
    while let Some(mut req) = receive(&mut sock)? {
        let no_reply = req.flags & FLAG_NO_REPLY != 0;
        let (result, fd) = handle(device, &mut req);
        if no_reply {
            if let Err(e) = result {
                log::warn!("vfio-user command {} failed: {e}", req.command);
            }
            continue;
        }
        match result {
            Ok(body) => send(&mut sock, req.id, req.command, None, &body, fd)?,
            Err(e) => {
                log::debug!("vfio-user command {} failed: {e}", req.command);
                send(&mut sock, req.id, req.command, Some(e.raw_os_error().unwrap_or(libc::EINVAL)), &[], None)?
            }
        }
    }
    Ok(())
}

fn handle(device: &mut dyn Device, req: &mut Request) -> (io::Result<Vec<u8>>, Option<RawFd>) {
    let fds = std::mem::take(&mut req.fds);
    let b = &req.body;
    match req.command {
        cmd::VERSION => {
            let result = (|| {
                let major = u16::from_le_bytes(b.get(0..2).ok_or_else(|| invalid("short version"))?.try_into().unwrap());
                if major != 0 {
                    return Err(io::Error::from_raw_os_error(libc::ENOTSUP));
                }
                // Version 0.0, the only one QEMU speaks; the reply may not be newer than the
                // client's.
                let mut out = Vec::new();
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(CAPABILITIES.as_bytes());
                out.push(0);
                Ok(out)
            })();
            (result, None)
        }
        cmd::DMA_MAP => (Ok(Vec::new()), None),
        cmd::DMA_UNMAP => (Ok(b.get(..24).unwrap_or(b).to_vec()), None),
        cmd::DEVICE_GET_INFO => {
            let argsz = le_u32(b, 0).unwrap_or(16).clamp(16, 24);
            let mut out = Vec::new();
            for v in [argsz, DEVICE_FLAGS_PCI | DEVICE_FLAGS_RESET, region::COUNT, irq::COUNT] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.resize(argsz as usize, 0);
            (Ok(out), None)
        }
        cmd::DEVICE_GET_REGION_INFO => {
            let result = le_u32(b, 8).map(|index| {
                let info = if index < region::COUNT { device.region_info(index) } else { RegionInfo::default() };
                let mut flags = 0;
                if info.readable {
                    flags |= REGION_FLAG_READ;
                }
                if info.writable {
                    flags |= REGION_FLAG_WRITE;
                }
                if info.mmap_fd.is_some() {
                    flags |= REGION_FLAG_MMAP;
                }
                let mut out = Vec::new();
                for v in [32u32, flags, index, 0] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
                out.extend_from_slice(&info.size.to_le_bytes());
                out.extend_from_slice(&0u64.to_le_bytes());
                (out, info.mmap_fd)
            });
            match result {
                Ok((out, fd)) => (Ok(out), fd),
                Err(e) => (Err(e), None),
            }
        }
        cmd::DEVICE_GET_IRQ_INFO => {
            let result = le_u32(b, 8).map(|index| {
                let info = if index < irq::COUNT { device.irq_info(index) } else { IrqInfo::default() };
                let mut flags = IRQ_INFO_EVENTFD;
                if info.maskable {
                    flags |= IRQ_INFO_MASKABLE;
                }
                if info.automasked {
                    flags |= IRQ_INFO_AUTOMASKED;
                }
                if index == irq::MSIX {
                    flags |= IRQ_INFO_NORESIZE;
                }
                let mut out = Vec::new();
                for v in [16u32, flags, index, info.count] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
                out
            });
            (result, None)
        }
        cmd::DEVICE_SET_IRQS => (set_irqs(device, b, fds).map(|_| Vec::new()), None),
        cmd::REGION_READ => {
            let result = (|| {
                let offset = le_u64(b, 0)?;
                let region = le_u32(b, 8)?;
                let count = le_u32(b, 12)? as usize;
                if count > MAX_MESSAGE {
                    return Err(invalid("read too large"));
                }
                let mut out = b[..16].to_vec();
                out.resize(16 + count, 0);
                device.read(region, offset, &mut out[16..])?;
                Ok(out)
            })();
            (result, None)
        }
        cmd::REGION_WRITE => {
            let result = (|| {
                let offset = le_u64(b, 0)?;
                let region = le_u32(b, 8)?;
                let count = le_u32(b, 12)? as usize;
                let data = b.get(16..16 + count).ok_or_else(|| invalid("short write"))?;
                device.write(region, offset, data)?;
                Ok(b[..16].to_vec())
            })();
            (result, None)
        }
        cmd::DEVICE_RESET => {
            device.reset();
            (Ok(Vec::new()), None)
        }
        _ => (Err(io::Error::from_raw_os_error(libc::ENOTSUP)), None),
    }
}

fn set_irqs(device: &mut dyn Device, b: &[u8], fds: Vec<OwnedFd>) -> io::Result<()> {
    let flags = le_u32(b, 4)?;
    let index = le_u32(b, 8)?;
    let start = le_u32(b, 12)?;
    let count = le_u32(b, 16)?;
    // The range must lie within the index's vectors, and each descriptor have one.
    let vectors = if index < irq::COUNT { device.irq_info(index).count } else { 0 };
    if start.checked_add(count).is_none_or(|end| end > vectors) || fds.len() > count as usize {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    let action = if flags & IRQ_SET_ACTION_MASK != 0 {
        IrqAction::Mask
    } else if flags & IRQ_SET_ACTION_UNMASK != 0 {
        IrqAction::Unmask
    } else if flags & IRQ_SET_ACTION_TRIGGER == 0 {
        return Err(invalid("no interrupt action"));
    } else if flags & IRQ_SET_DATA_EVENTFD != 0 {
        // One descriptor per vector; QEMU sends none to disconnect the range.
        let mut list: Vec<Option<OwnedFd>> = fds.into_iter().map(Some).collect();
        list.resize_with(count as usize, || None);
        IrqAction::SetEventFds(list)
    } else if flags & IRQ_SET_DATA_BOOL != 0 {
        let data = b.get(20..20 + count as usize).ok_or_else(|| invalid("short interrupt data"))?;
        IrqAction::Trigger(data.iter().map(|&v| v != 0).collect())
    } else if flags & IRQ_SET_DATA_NONE != 0 {
        if count == 0 { IrqAction::SetEventFds(Vec::new()) } else { IrqAction::Trigger(vec![true; count as usize]) }
    } else {
        return Err(invalid("no interrupt data type"));
    };
    device.set_irqs(index, start, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device with one 4-byte register in BAR0 and nothing else.
    struct Echo {
        reg: [u8; 4],
        irqs: Vec<(u32, u32, String)>,
        resets: u32,
    }

    impl Device for Echo {
        fn region_info(&self, index: u32) -> RegionInfo {
            if index == region::BAR0 { RegionInfo { size: 4, readable: true, writable: true, mmap_fd: None } } else { RegionInfo::default() }
        }
        fn irq_info(&self, index: u32) -> IrqInfo {
            IrqInfo { count: (index == irq::MSIX) as u32 * 2, ..Default::default() }
        }
        fn read(&mut self, _: u32, offset: u64, data: &mut [u8]) -> io::Result<()> {
            data.copy_from_slice(&self.reg[offset as usize..offset as usize + data.len()]);
            Ok(())
        }
        fn write(&mut self, _: u32, offset: u64, data: &[u8]) -> io::Result<()> {
            self.reg[offset as usize..offset as usize + data.len()].copy_from_slice(data);
            Ok(())
        }
        fn set_irqs(&mut self, index: u32, start: u32, action: IrqAction) -> io::Result<()> {
            let what = match action {
                IrqAction::SetEventFds(v) => format!("fds {}", v.iter().filter(|f| f.is_some()).count()),
                IrqAction::Trigger(v) => format!("trigger {}", v.len()),
                IrqAction::Mask => "mask".into(),
                IrqAction::Unmask => "unmask".into(),
            };
            self.irqs.push((index, start, what));
            Ok(())
        }
        fn reset(&mut self) {
            self.resets += 1;
        }
    }

    fn request(sock: &mut UnixStream, id: u16, command: u16, flags: u32, body: &[u8]) {
        let mut msg = Vec::new();
        msg.extend_from_slice(&id.to_le_bytes());
        msg.extend_from_slice(&command.to_le_bytes());
        msg.extend_from_slice(&((HEADER + body.len()) as u32).to_le_bytes());
        msg.extend_from_slice(&flags.to_le_bytes());
        msg.extend_from_slice(&0u32.to_le_bytes());
        msg.extend_from_slice(body);
        sock.write_all(&msg).unwrap();
    }

    fn reply(sock: &mut UnixStream) -> (u16, u32, u32, Vec<u8>) {
        let mut h = [0u8; HEADER];
        sock.read_exact(&mut h).unwrap();
        let size = u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize;
        let mut body = vec![0u8; size - HEADER];
        sock.read_exact(&mut body).unwrap();
        (u16::from_le_bytes([h[0], h[1]]), u32::from_le_bytes(h[8..12].try_into().unwrap()), u32::from_le_bytes(h[12..16].try_into().unwrap()), body)
    }

    #[test]
    fn conversation() {
        let (mut client, server) = UnixStream::pair().unwrap();
        let handle = std::thread::spawn(move || {
            let mut dev = Echo { reg: [0; 4], irqs: Vec::new(), resets: 0 };
            serve(server, &mut dev).unwrap();
            dev
        });

        request(&mut client, 1, cmd::VERSION, 0, &[0, 0, 0, 0, b'{', b'}', 0]);
        let (id, flags, _, body) = reply(&mut client);
        assert_eq!((id, flags & 0xF), (1, FLAG_REPLY));
        assert_eq!(&body[..4], &[0, 0, 0, 0]);
        assert_eq!(*body.last().unwrap(), 0);
        let caps: serde_json::Value = serde_json::from_slice(&body[4..body.len() - 1]).unwrap();
        assert_eq!(caps["capabilities"]["max_msg_fds"], 16);

        let mut info = vec![0u8; 24];
        info[..4].copy_from_slice(&24u32.to_le_bytes());
        request(&mut client, 2, cmd::DEVICE_GET_INFO, 0, &info);
        let (_, _, _, body) = reply(&mut client);
        assert_eq!(le_u32(&body, 8).unwrap(), region::COUNT);
        assert_eq!(le_u32(&body, 12).unwrap(), irq::COUNT);

        let mut ri = vec![0u8; 32];
        ri[8..12].copy_from_slice(&region::BAR0.to_le_bytes());
        request(&mut client, 3, cmd::DEVICE_GET_REGION_INFO, 0, &ri);
        let (_, _, _, body) = reply(&mut client);
        assert_eq!(le_u32(&body, 4).unwrap(), REGION_FLAG_READ | REGION_FLAG_WRITE);
        assert_eq!(le_u64(&body, 16).unwrap(), 4);

        // A posted write gets no reply; the read after it sees it.
        let mut w = Vec::new();
        w.extend_from_slice(&0u64.to_le_bytes());
        w.extend_from_slice(&0u32.to_le_bytes());
        w.extend_from_slice(&4u32.to_le_bytes());
        w.extend_from_slice(&0xDEADBEEFu32.to_le_bytes());
        request(&mut client, 4, cmd::REGION_WRITE, FLAG_NO_REPLY, &w);
        request(&mut client, 5, cmd::REGION_READ, 0, &w[..16]);
        let (id, _, _, body) = reply(&mut client);
        assert_eq!(id, 5);
        assert_eq!(le_u32(&body, 16).unwrap(), 0xDEADBEEF);

        let mut set = Vec::new();
        for v in [20u32, IRQ_SET_DATA_BOOL | IRQ_SET_ACTION_TRIGGER, irq::MSIX, 0, 2] {
            set.extend_from_slice(&v.to_le_bytes());
        }
        set.extend_from_slice(&[1, 0]);
        request(&mut client, 6, cmd::DEVICE_SET_IRQS, 0, &set);
        reply(&mut client);

        // Vectors beyond the index's are refused, however many are asked for.
        let mut set = Vec::new();
        for v in [20u32, IRQ_SET_DATA_NONE | IRQ_SET_ACTION_TRIGGER, irq::MSIX, 1, u32::MAX] {
            set.extend_from_slice(&v.to_le_bytes());
        }
        request(&mut client, 9, cmd::DEVICE_SET_IRQS, 0, &set);
        let (_, flags, error, _) = reply(&mut client);
        assert!(flags & FLAG_ERROR != 0);
        assert_eq!(error as i32, libc::EINVAL);

        request(&mut client, 7, 99, 0, &[]);
        let (_, flags, error, _) = reply(&mut client);
        assert!(flags & FLAG_ERROR != 0);
        assert_eq!(error as i32, libc::ENOTSUP);

        request(&mut client, 8, cmd::DEVICE_RESET, 0, &[]);
        reply(&mut client);
        drop(client);
        let dev = handle.join().unwrap();
        assert_eq!(dev.irqs, vec![(irq::MSIX, 0, "trigger 2".to_owned())]);
        assert_eq!(dev.resets, 1);
    }
}
