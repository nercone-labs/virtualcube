//! A machine's screen in shared memory, for clients to map.
//!
//! One file per screen size in the machine's runtime directory (private to the user):
//! a [`ScreenHeader`] and BGRX pixels at [`ScreenHeader::PIXELS_OFFSET`]. When the size
//! changes a new file is made and the old one unlinked; a client that still maps the old one
//! keeps a valid mapping until it moves to the new file, which `display.wait` names.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use vcube_api::protocol::ScreenHeader;

/// Numbers the files, so a new one never has an old one's name.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A mapped screen file.
pub struct ShmPixels {
    path: PathBuf,
    ptr: *mut u8,
    len: usize,
    pixels_len: usize,
    _file: File,
}

// SAFETY: the mapping is owned by this value; access goes through &self / &mut self.
unsafe impl Send for ShmPixels {}
// SAFETY: as above; shared reads of plain bytes.
unsafe impl Sync for ShmPixels {}

impl ShmPixels {
    /// Makes a black `width`×`height` screen file in `dir`.
    pub fn create(dir: &Path, width: u32, height: u32) -> io::Result<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let pixels_len = width as usize * height as usize * 4;
        let len = ScreenHeader::PIXELS_OFFSET + pixels_len;
        let path = dir.join(format!("screen-{}-{}.shm", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&path)?;
        file.set_len(len as u64)?;
        // SAFETY: a new shared mapping of a file of `len` bytes that this value owns.
        let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if ptr == libc::MAP_FAILED {
            let e = io::Error::last_os_error();
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
        let header = ScreenHeader { magic: ScreenHeader::MAGIC, version: ScreenHeader::VERSION, width, height, stride: width * 4, _reserved: 0, seq: 0 };
        // SAFETY: the mapping is at least a page, which the header fits in; it is aligned.
        unsafe { std::ptr::write(ptr as *mut ScreenHeader, header) };
        Ok(Self { path, ptr: ptr as *mut u8, len, pixels_len, _file: file })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn pixels(&self) -> &[u8] {
        // SAFETY: the pixels follow the header inside the mapping.
        unsafe { std::slice::from_raw_parts(self.ptr.add(ScreenHeader::PIXELS_OFFSET), self.pixels_len) }
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, borrowed mutably through &mut self.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.add(ScreenHeader::PIXELS_OFFSET), self.pixels_len) }
    }

    /// Bumps the header's sequence number after the pixels were written.
    pub fn publish(&self) {
        // SAFETY: `seq` is an aligned u64 at offset 24 of the mapping, only written here.
        let seq = unsafe { &*(self.ptr.add(24) as *const AtomicU64) };
        seq.fetch_add(1, Ordering::Release);
    }
}

impl Drop for ShmPixels {
    fn drop(&mut self) {
        // SAFETY: unmaps the mapping made in `create`.
        unsafe { libc::munmap(self.ptr as *mut libc::c_void, self.len) };
        let _ = std::fs::remove_file(&self.path);
    }
}
