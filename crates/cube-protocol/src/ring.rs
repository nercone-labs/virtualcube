//! A single-producer, single-consumer ring of variable-length records in shared memory.
//!
//! ```text
//! +0    head   (u32, written by the producer: bytes ever written)
//! +64   tail   (u32, written by the consumer: bytes ever read)
//! +128  wake   (u32, set by a consumer about to sleep)
//! +256  data   (capacity bytes, a power of two)
//! ```
//!
//! `head` and `tail` run freely and wrap at 2^32; `head - tail` is the bytes in use. Each
//! record is an 8-byte header (the payload length, then a reserved word) and the payload,
//! padded to 8 bytes. A record may wrap around the end of the data.
//!
//! The two sides are in different address spaces (the guest and the host process), so the
//! ring is built on raw pointers to memory both sides map. The counters are on their own cache
//! lines, so the producer and the consumer do not slow each other down.
//!
//! Waking: a consumer that finds the ring empty sets `wake`, checks once more, and sleeps (on
//! its interrupt or eventfd). A producer checks `wake` after publishing a record and, when it is
//! set, clears it and notifies (the guest rings the doorbell; the host raises an interrupt).

use core::ptr::NonNull;
use core::sync::atomic::{AtomicU32, Ordering, fence};

/// The bytes of the ring header before the data.
pub const RING_HEADER_SIZE: usize = 256;
const HEAD: usize = 0;
const TAIL: usize = 64;
const WAKE: usize = 128;
const RECORD_HEADER: u32 = 8;

/// The largest payload of one record.
pub const MAX_RECORD: u32 = 256 << 10;

/// Why a record could not be written or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingError {
    /// There is not room for the record now; try again after the consumer reads.
    Full,
    /// The record is larger than [`MAX_RECORD`] or the ring.
    TooLarge,
    /// The other side wrote counters or a length that cannot be right; the ring must be reset.
    Corrupt,
    /// The buffer given for reading is smaller than the record (its length is in the error).
    BufferTooSmall(u32),
}

impl core::fmt::Display for RingError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Full => f.write_str("ring is full"),
            Self::TooLarge => f.write_str("record is too large for the ring"),
            Self::Corrupt => f.write_str("ring counters are corrupt"),
            Self::BufferTooSmall(n) => write!(f, "buffer too small for a {n}-byte record"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for RingError {}

#[derive(Clone, Copy)]
struct Raw {
    base: NonNull<u8>,
    capacity: u32,
}

// The ring is shared memory; each handle only touches its own side's counter.
unsafe impl Send for Raw {}

impl Raw {
    /// # Safety
    /// `base` points to `RING_HEADER_SIZE + capacity` bytes that stay mapped while the handle
    /// lives, aligned to 64 bytes.
    unsafe fn new(base: NonNull<u8>, capacity: u32) -> Self {
        assert!(capacity.is_power_of_two() && capacity >= 4096, "ring capacity must be a power of two of at least 4096");
        assert!((base.as_ptr() as usize).is_multiple_of(64), "ring must be 64-byte aligned");
        Self { base, capacity }
    }

    fn counter(&self, offset: usize) -> &AtomicU32 {
        // SAFETY: offset is one of the header's counters, inside the mapping and aligned.
        unsafe { &*(self.base.as_ptr().add(offset) as *const AtomicU32) }
    }

    fn data(&self) -> *mut u8 {
        // SAFETY: the data follows the header inside the mapping.
        unsafe { self.base.as_ptr().add(RING_HEADER_SIZE) }
    }

    /// Copies `src` into the data at free-running position `pos`, wrapping.
    fn write_at(&self, pos: u32, src: &[u8]) {
        let start = (pos & (self.capacity - 1)) as usize;
        let first = src.len().min(self.capacity as usize - start);
        // SAFETY: both parts lie inside the data area; the consumer does not read them until
        // `head` is published.
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr(), self.data().add(start), first);
            core::ptr::copy_nonoverlapping(src.as_ptr().add(first), self.data(), src.len() - first);
        }
    }

    /// Copies from the data at free-running position `pos` into `dst`, wrapping.
    fn read_at(&self, pos: u32, dst: &mut [u8]) {
        let start = (pos & (self.capacity - 1)) as usize;
        let first = dst.len().min(self.capacity as usize - start);
        // SAFETY: both parts lie inside the data area and were published by `head`.
        unsafe {
            core::ptr::copy_nonoverlapping(self.data().add(start), dst.as_mut_ptr(), first);
            core::ptr::copy_nonoverlapping(self.data(), dst.as_mut_ptr().add(first), dst.len() - first);
        }
    }

    fn used(&self) -> Result<u32, RingError> {
        let head = self.counter(HEAD).load(Ordering::Acquire);
        let tail = self.counter(TAIL).load(Ordering::Acquire);
        let used = head.wrapping_sub(tail);
        if used > self.capacity { Err(RingError::Corrupt) } else { Ok(used) }
    }
}

const fn padded(len: u32) -> u32 {
    (len + 7) & !7
}

/// Sets the counters of a ring to zero. Only the side that owns the memory (the host) does
/// this, while neither handle is in use.
///
/// # Safety
/// `base` points to at least [`RING_HEADER_SIZE`] writable bytes.
pub unsafe fn reset(base: NonNull<u8>) {
    for offset in [HEAD, TAIL, WAKE] {
        // SAFETY: inside the header, per the caller.
        unsafe { (*(base.as_ptr().add(offset) as *const AtomicU32)).store(0, Ordering::SeqCst) };
    }
}

/// The writing side of a ring.
pub struct Producer {
    raw: Raw,
}

impl Producer {
    /// # Safety
    /// `base` points to `RING_HEADER_SIZE + capacity` bytes of shared memory, aligned to 64,
    /// that stay mapped while the producer lives; no other producer of the ring exists.
    pub unsafe fn new(base: NonNull<u8>, capacity: u32) -> Self {
        // SAFETY: per the caller.
        Self { raw: unsafe { Raw::new(base, capacity) } }
    }

    /// The bytes free for records (headers and padding included).
    pub fn free(&self) -> Result<u32, RingError> {
        Ok(self.raw.capacity - self.raw.used()?)
    }

    /// Writes one record. Returns whether the consumer asked to be woken, in which case the
    /// caller notifies it.
    pub fn push(&mut self, payload: &[u8]) -> Result<bool, RingError> {
        self.push_with(payload.len() as u32, |buf| buf.copy_from_slice(payload))
    }

    /// Writes one record of `len` bytes, filled in place by `fill` through a scratch buffer.
    /// Returns whether the consumer asked to be woken.
    pub fn push_with(&mut self, len: u32, fill: impl FnOnce(&mut [u8])) -> Result<bool, RingError> {
        if len > MAX_RECORD || RECORD_HEADER + padded(len) > self.raw.capacity {
            return Err(RingError::TooLarge);
        }
        let need = RECORD_HEADER + padded(len);
        if self.free()? < need {
            return Err(RingError::Full);
        }
        let head = self.raw.counter(HEAD).load(Ordering::Relaxed);
        let mut header = [0u8; RECORD_HEADER as usize];
        header[..4].copy_from_slice(&len.to_le_bytes());
        self.raw.write_at(head, &header);
        // Records are small; fill through a stack buffer when it fits, so `fill` sees one
        // contiguous slice even where the record wraps.
        let pos = head.wrapping_add(RECORD_HEADER);
        let start = (pos & (self.raw.capacity - 1)) as usize;
        if start + len as usize <= self.raw.capacity as usize {
            // SAFETY: contiguous inside the data area, not yet published.
            let slice = unsafe { core::slice::from_raw_parts_mut(self.raw.data().add(start), len as usize) };
            fill(slice);
        } else {
            #[cfg(feature = "alloc")]
            {
                let mut scratch = alloc::vec![0u8; len as usize];
                fill(&mut scratch);
                self.raw.write_at(pos, &scratch);
            }
            #[cfg(not(feature = "alloc"))]
            {
                let mut scratch = [0u8; 4096];
                if len as usize > scratch.len() {
                    return Err(RingError::TooLarge);
                }
                fill(&mut scratch[..len as usize]);
                self.raw.write_at(pos, &scratch[..len as usize]);
            }
        }
        self.raw.counter(HEAD).store(head.wrapping_add(need), Ordering::Release);
        fence(Ordering::SeqCst);
        Ok(self.raw.counter(WAKE).swap(0, Ordering::AcqRel) != 0)
    }
}

/// The reading side of a ring.
pub struct Consumer {
    raw: Raw,
}

impl Consumer {
    /// # Safety
    /// As [`Producer::new`], for the one consumer of the ring.
    pub unsafe fn new(base: NonNull<u8>, capacity: u32) -> Self {
        // SAFETY: per the caller.
        Self { raw: unsafe { Raw::new(base, capacity) } }
    }

    /// Whether a record is waiting.
    pub fn is_empty(&self) -> Result<bool, RingError> {
        Ok(self.raw.used()? == 0)
    }

    /// Reads the next record into `buf` and returns its length, or `None` when the ring is
    /// empty.
    pub fn pop(&mut self, buf: &mut [u8]) -> Result<Option<usize>, RingError> {
        let used = self.raw.used()?;
        if used == 0 {
            return Ok(None);
        }
        if used < RECORD_HEADER {
            return Err(RingError::Corrupt);
        }
        let tail = self.raw.counter(TAIL).load(Ordering::Relaxed);
        let mut header = [0u8; RECORD_HEADER as usize];
        self.raw.read_at(tail, &mut header);
        let len = u32::from_le_bytes(header[..4].try_into().unwrap());
        if len > MAX_RECORD || RECORD_HEADER + padded(len) > used {
            return Err(RingError::Corrupt);
        }
        if (len as usize) > buf.len() {
            return Err(RingError::BufferTooSmall(len));
        }
        self.raw.read_at(tail.wrapping_add(RECORD_HEADER), &mut buf[..len as usize]);
        self.raw.counter(TAIL).store(tail.wrapping_add(RECORD_HEADER + padded(len)), Ordering::Release);
        Ok(Some(len as usize))
    }

    /// Asks the producer to notify on its next record. Returns `true` when a record arrived
    /// meanwhile, in which case the caller reads instead of sleeping.
    pub fn arm_wake(&mut self) -> Result<bool, RingError> {
        self.raw.counter(WAKE).store(1, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        if self.raw.used()? != 0 {
            self.raw.counter(WAKE).store(0, Ordering::Relaxed);
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use std::vec;
    use std::vec::Vec;

    #[repr(C, align(64))]
    struct Mem([u8; RING_HEADER_SIZE + 4096]);

    fn ring() -> (Box<Mem>, Producer, Consumer) {
        let mut mem = Box::new(Mem([0; RING_HEADER_SIZE + 4096]));
        let base = NonNull::new(mem.0.as_mut_ptr()).unwrap();
        unsafe {
            reset(base);
            (mem, Producer::new(base, 4096), Consumer::new(base, 4096))
        }
    }

    #[test]
    fn push_pop_and_wrap() {
        let (_mem, mut p, mut c) = ring();
        let mut buf = vec![0u8; 4096];
        assert_eq!(c.pop(&mut buf), Ok(None));
        // Many records of odd sizes wrap the ring many times.
        for round in 0..2000u32 {
            let len = (round * 37) % 900 + 1;
            let payload: Vec<u8> = (0..len).map(|i| (i ^ round) as u8).collect();
            p.push(&payload).unwrap();
            let n = c.pop(&mut buf).unwrap().unwrap();
            assert_eq!(&buf[..n], &payload[..]);
        }
        assert!(c.is_empty().unwrap());
    }

    #[test]
    fn full_and_too_large() {
        let (_mem, mut p, mut c) = ring();
        let chunk = [7u8; 1000];
        let mut pushed = 0;
        while p.push(&chunk).is_ok() {
            pushed += 1;
        }
        assert_eq!(pushed, 4);
        assert_eq!(p.push(&chunk), Err(RingError::Full));
        assert_eq!(p.push(&[0u8; 5000]), Err(RingError::TooLarge));
        let mut small = [0u8; 10];
        assert_eq!(c.pop(&mut small), Err(RingError::BufferTooSmall(1000)));
    }

    #[test]
    fn wake_protocol() {
        let (_mem, mut p, mut c) = ring();
        assert_eq!(c.arm_wake(), Ok(false));
        assert_eq!(p.push(b"x"), Ok(true));
        // Already consumed the wake request.
        assert_eq!(p.push(b"y"), Ok(false));
        assert_eq!(c.arm_wake(), Ok(true));
    }

    #[test]
    fn corrupt_counters_are_detected() {
        let (mut mem, _p, mut c) = ring();
        mem.0[HEAD..HEAD + 4].copy_from_slice(&9000u32.to_le_bytes());
        let mut buf = [0u8; 16];
        assert_eq!(c.pop(&mut buf), Err(RingError::Corrupt));
    }

    #[test]
    fn threads() {
        let (mem, mut p, mut c) = ring();
        let producer = std::thread::spawn(move || {
            for i in 0u32..100_000 {
                let bytes = i.to_le_bytes();
                loop {
                    match p.push(&bytes[..(i % 4 + 1) as usize]) {
                        Ok(_) => break,
                        Err(RingError::Full) => std::thread::yield_now(),
                        Err(e) => panic!("{e}"),
                    }
                }
            }
        });
        let mut buf = [0u8; 8];
        let mut i = 0u32;
        while i < 100_000 {
            if let Some(n) = c.pop(&mut buf).unwrap() {
                assert_eq!(n, (i % 4 + 1) as usize);
                assert_eq!(buf[..n], i.to_le_bytes()[..n]);
                i += 1;
            } else {
                std::thread::yield_now();
            }
        }
        producer.join().unwrap();
        drop(mem);
    }
}
