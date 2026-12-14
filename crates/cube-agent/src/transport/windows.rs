//! The CUBE device on Windows, through the `cubepci` driver (`guest/windows/driver`).
//!
//! The driver maps the shared memory into the calling process and offers four control
//! codes, kept in step with `guest/windows/driver/cube_ioctl.h`.

use crate::link::Transport;
use std::io;
use std::ptr::NonNull;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::w;

const fn ctl_code(function: u32) -> u32 {
    // FILE_DEVICE_UNKNOWN, METHOD_BUFFERED, FILE_ANY_ACCESS.
    (0x22 << 16) | (function << 2)
}

pub const IOCTL_CUBE_READ_REG: u32 = ctl_code(0x800);
pub const IOCTL_CUBE_WRITE_REG: u32 = ctl_code(0x801);
pub const IOCTL_CUBE_MAP_SHM: u32 = ctl_code(0x802);
pub const IOCTL_CUBE_WAIT_IRQ: u32 = ctl_code(0x803);

struct Handle(HANDLE);

unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle this process opened.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn open(overlapped: bool) -> io::Result<Handle> {
    let flags = if overlapped { FILE_FLAG_OVERLAPPED } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
    // SAFETY: a constant path; the handle is owned by the returned value.
    let h = unsafe { CreateFileW(w!(r"\\.\CubePci"), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, flags, None) }
        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, format!("no CUBE device driver ({e}): install the VirtualCUBE guest tools")))?;
    Ok(Handle(h))
}

fn ioctl(h: &Handle, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<u32> {
    let mut returned = 0u32;
    // SAFETY: buffers are valid for their lengths during the synchronous call.
    unsafe {
        DeviceIoControl(
            h.0,
            code,
            (!input.is_empty()).then_some(input.as_ptr().cast()),
            input.len() as u32,
            (!output.is_empty()).then_some(output.as_mut_ptr().cast()),
            output.len() as u32,
            Some(&mut returned),
            None,
        )
    }
    .map_err(|e| io::Error::other(e.to_string()))?;
    Ok(returned)
}

pub struct WindowsTransport {
    sync: Handle,
    irq: Handle,
    event: Handle,
    shm: NonNull<u8>,
    shm_len: usize,
}

unsafe impl Send for WindowsTransport {}

impl WindowsTransport {
    pub fn open() -> io::Result<Self> {
        let sync = open(false)?;
        let irq = open(true)?;
        let mut out = [0u8; 16];
        if ioctl(&sync, IOCTL_CUBE_MAP_SHM, &[], &mut out)? as usize != out.len() {
            return Err(io::Error::other("the driver answered the mapping request short"));
        }
        let addr = u64::from_le_bytes(out[..8].try_into().unwrap()) as usize;
        let len = u64::from_le_bytes(out[8..].try_into().unwrap()) as usize;
        let shm = NonNull::new(addr as *mut u8).filter(|_| len > 0).ok_or_else(|| io::Error::other("the driver mapped no shared memory"))?;
        // SAFETY: an unnamed manual-reset event.
        let event = Handle(unsafe { CreateEventW(None, true, false, None) }.map_err(|e| io::Error::other(e.to_string()))?);
        Ok(Self { sync, irq, event, shm, shm_len: len })
    }
}

impl Transport for WindowsTransport {
    fn read_reg(&self, offset: u32) -> u32 {
        let mut out = [0u8; 4];
        match ioctl(&self.sync, IOCTL_CUBE_READ_REG, &offset.to_le_bytes(), &mut out) {
            Ok(_) => u32::from_le_bytes(out),
            Err(_) => u32::MAX,
        }
    }

    fn write_reg(&self, offset: u32, value: u32) {
        let mut input = [0u8; 8];
        input[..4].copy_from_slice(&offset.to_le_bytes());
        input[4..].copy_from_slice(&value.to_le_bytes());
        let _ = ioctl(&self.sync, IOCTL_CUBE_WRITE_REG, &input, &mut []);
    }

    fn shm(&self) -> (NonNull<u8>, usize) {
        (self.shm, self.shm_len)
    }

    fn wait_interrupt(&self, timeout: Duration) -> io::Result<()> {
        let mut out = [0u8; 4];
        let mut ov = OVERLAPPED { hEvent: self.event.0, ..Default::default() };
        let mut returned = 0u32;
        // SAFETY: `out` and `ov` outlive the request: it completes or is cancelled and
        // waited for before returning.
        unsafe {
            let r = DeviceIoControl(self.irq.0, IOCTL_CUBE_WAIT_IRQ, None, 0, Some(out.as_mut_ptr().cast()), 4, Some(&mut returned), Some(&mut ov));
            match r {
                Ok(()) => return Ok(()),
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                Err(e) => return Err(io::Error::other(e.to_string())),
            }
            // Rounded up: a timeout under a millisecond must not become a wait that returns at
            // once, which would spin until the caller's deadline. INFINITE is u32::MAX.
            let millis = timeout.as_micros().div_ceil(1000).min(u32::MAX as u128 - 1) as u32;
            if WaitForSingleObject(self.event.0, millis) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.irq.0, Some(&ov));
            }
            let _ = GetOverlappedResult(self.irq.0, &ov, &mut returned, true);
        }
        Ok(())
    }
}
