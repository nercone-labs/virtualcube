//! Capture from a host V4L2 camera, for the CUBE device to carry to the guest.
//!
//! Plain V4L2 ioctls with memory-mapped buffers: the frames (YUYV or MJPEG, as the camera
//! gives them) are copied once, from the driver's buffer into the CUBE surface slot.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::Duration;

const VIDIOC_QUERYCAP: libc::c_ulong = 0x8068_5600;
const VIDIOC_S_FMT: libc::c_ulong = 0xC0D0_5605;
const VIDIOC_REQBUFS: libc::c_ulong = 0xC014_5608;
const VIDIOC_QUERYBUF: libc::c_ulong = 0xC058_5609;
const VIDIOC_QBUF: libc::c_ulong = 0xC058_560F;
const VIDIOC_DQBUF: libc::c_ulong = 0xC058_5611;
const VIDIOC_STREAMON: libc::c_ulong = 0x4004_5612;
const VIDIOC_STREAMOFF: libc::c_ulong = 0x4004_5613;
const VIDIOC_S_PARM: libc::c_ulong = 0xC0CC_5616;
const BUF_TYPE_VIDEO_CAPTURE: u32 = 1;
const MEMORY_MMAP: u32 = 1;
const CAP_VIDEO_CAPTURE: u32 = 1;
const CAP_STREAMING: u32 = 0x0400_0000;
const BUFFERS: u32 = 4;

/// `YUYV`.
pub const FOURCC_YUYV: u32 = u32::from_le_bytes(*b"YUYV");
/// `MJPG`.
pub const FOURCC_MJPG: u32 = u32::from_le_bytes(*b"MJPG");

fn ioctl(fd: &File, request: libc::c_ulong, arg: &mut [u8]) -> io::Result<()> {
    loop {
        // SAFETY: `arg` is the structure the request expects, by size.
        let r = unsafe { libc::ioctl(fd.as_raw_fd(), request as _, arg.as_mut_ptr()) };
        if r == 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_ne_bytes());
}

fn get_u32(b: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(b[at..at + 4].try_into().unwrap())
}

/// A driver's buffer, mapped; unmapped when dropped.
struct Mapping {
    ptr: *mut u8,
    len: usize,
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: the mapping made in `Camera::open`, which nothing uses any more.
        unsafe { libc::munmap(self.ptr.cast(), self.len) };
    }
}

/// A camera, streaming.
pub struct Camera {
    file: File,
    buffers: Vec<Mapping>,
    pub width: u32,
    pub height: u32,
    pub fourcc: u32,
}

unsafe impl Send for Camera {}

impl Camera {
    /// Opens `path` and starts streaming at about `width`x`height` and `fps`; MJPEG is
    /// preferred (smaller frames at high resolutions), else YUYV.
    pub fn open(path: &Path, width: u32, height: u32, fps: u32) -> io::Result<Self> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
        let mut cap = [0u8; 104];
        ioctl(&file, VIDIOC_QUERYCAP, &mut cap)?;
        let caps = get_u32(&cap, 88); // device_caps
        let caps = if caps == 0 { get_u32(&cap, 84) } else { caps };
        if caps & CAP_VIDEO_CAPTURE == 0 || caps & CAP_STREAMING == 0 {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "not a streaming capture device"));
        }

        let mut chosen = None;
        for fourcc in [FOURCC_MJPG, FOURCC_YUYV] {
            let mut fmt = [0u8; 208];
            put_u32(&mut fmt, 0, BUF_TYPE_VIDEO_CAPTURE);
            put_u32(&mut fmt, 8, width);
            put_u32(&mut fmt, 12, height);
            put_u32(&mut fmt, 16, fourcc);
            put_u32(&mut fmt, 20, 1); // V4L2_FIELD_NONE
            if ioctl(&file, VIDIOC_S_FMT, &mut fmt).is_ok() && get_u32(&fmt, 16) == fourcc {
                chosen = Some((get_u32(&fmt, 8), get_u32(&fmt, 12), fourcc));
                break;
            }
        }
        let (width, height, fourcc) = chosen.ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "camera offers neither MJPEG nor YUYV"))?;

        // Frame rate: timeperframe = 1/fps, at offsets 12 and 16 of v4l2_captureparm.
        let mut parm = [0u8; 204];
        put_u32(&mut parm, 0, BUF_TYPE_VIDEO_CAPTURE);
        put_u32(&mut parm, 12, 1);
        put_u32(&mut parm, 16, fps.max(1));
        let _ = ioctl(&file, VIDIOC_S_PARM, &mut parm);

        let mut req = [0u8; 20];
        put_u32(&mut req, 0, BUFFERS);
        put_u32(&mut req, 4, BUF_TYPE_VIDEO_CAPTURE);
        put_u32(&mut req, 8, MEMORY_MMAP);
        ioctl(&file, VIDIOC_REQBUFS, &mut req)?;
        let count = get_u32(&req, 0);
        let mut buffers = Vec::new();
        for index in 0..count {
            let mut buf = [0u8; 88];
            put_u32(&mut buf, 0, index);
            put_u32(&mut buf, 4, BUF_TYPE_VIDEO_CAPTURE);
            put_u32(&mut buf, 60, MEMORY_MMAP);
            ioctl(&file, VIDIOC_QUERYBUF, &mut buf)?;
            let offset = get_u32(&buf, 64);
            let len = get_u32(&buf, 72) as usize;
            // SAFETY: the driver's buffer, at the offset it gave.
            let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, file.as_raw_fd(), offset as libc::off_t) };
            if ptr == libc::MAP_FAILED {
                return Err(io::Error::last_os_error());
            }
            buffers.push(Mapping { ptr: ptr.cast(), len });
            ioctl(&file, VIDIOC_QBUF, &mut buf)?;
        }
        let mut ty = BUF_TYPE_VIDEO_CAPTURE.to_ne_bytes();
        ioctl(&file, VIDIOC_STREAMON, &mut ty)?;
        Ok(Self { file, buffers, width, height, fourcc })
    }

    /// Waits up to `timeout` for a frame and hands its bytes to `f`.
    pub fn next_frame<R>(&mut self, timeout: Duration, f: impl FnOnce(&[u8]) -> R) -> io::Result<Option<R>> {
        let mut pfd = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one pollfd.
        let n = unsafe { libc::poll(&mut pfd, 1, timeout.as_millis().min(i32::MAX as u128) as i32) };
        if n < 0 {
            let err = io::Error::last_os_error();
            // A signal is no frame: the caller asks again.
            return if err.kind() == io::ErrorKind::Interrupted { Ok(None) } else { Err(err) };
        }
        if n == 0 {
            return Ok(None);
        }
        let mut buf = [0u8; 88];
        put_u32(&mut buf, 4, BUF_TYPE_VIDEO_CAPTURE);
        put_u32(&mut buf, 60, MEMORY_MMAP);
        ioctl(&self.file, VIDIOC_DQBUF, &mut buf)?;
        let index = get_u32(&buf, 0) as usize;
        let used = get_u32(&buf, 8) as usize;
        let map = self.buffers.get(index).ok_or_else(|| io::Error::other("driver returned an unknown buffer"))?;
        // SAFETY: the mapping is `len` bytes; the driver does not write it until re-queued.
        let data = unsafe { std::slice::from_raw_parts(map.ptr, used.min(map.len)) };
        let result = f(data);
        ioctl(&self.file, VIDIOC_QBUF, &mut buf)?;
        Ok(Some(result))
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // The buffers unmap themselves, after this.
        let mut ty = BUF_TYPE_VIDEO_CAPTURE.to_ne_bytes();
        let _ = ioctl(&self.file, VIDIOC_STREAMOFF, &mut ty);
    }
}
