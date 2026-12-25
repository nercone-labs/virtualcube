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

// The ring is shared memory; each handle only writes its own side's counter.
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

    /// Copies `src` into the data at free-running position `pos`, wrapping. `src` is at most
    /// the capacity long.
    fn write_at(&self, pos: u32, src: &[u8]) {
        debug_assert!(src.len() <= self.capacity as usize);
        let start = (pos & (self.capacity - 1)) as usize;
        let first = src.len().min(self.capacity as usize - start);
        // SAFETY: both parts lie inside the data area (positions are masked, lengths bounded
        // by the capacity); the consumer does not read them until `head` is published.
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr(), self.data().add(start), first);
            core::ptr::copy_nonoverlapping(src.as_ptr().add(first), self.data(), src.len() - first);
        }
    }

    /// Copies from the data at free-running position `pos` into `dst`, wrapping. `dst` is at
    /// most the capacity long.
    fn read_at(&self, pos: u32, dst: &mut [u8]) {
        debug_assert!(dst.len() <= self.capacity as usize);
        let start = (pos & (self.capacity - 1)) as usize;
        let first = dst.len().min(self.capacity as usize - start);
        // SAFETY: both parts lie inside the data area. The peer may write to it at any time
        // (it is shared memory); the bytes are copied once, into memory only this side owns.
        unsafe {
            core::ptr::copy_nonoverlapping(self.data().add(start), dst.as_mut_ptr(), first);
            core::ptr::copy_nonoverlapping(self.data(), dst.as_mut_ptr().add(first), dst.len() - first);
        }
    }

    /// The bytes in use between `head` and `tail`, or `Corrupt` when that cannot be.
    fn used(&self, head: u32, tail: u32) -> Result<u32, RingError> {
        let used = head.wrapping_sub(tail);
        if used > self.capacity { Err(RingError::Corrupt) } else { Ok(used) }
    }

    /// Follows a reset of the ring: when this side's own counter in the shared memory reads
    /// zero although the handle's copy is not, the owner of the memory reset the ring
    /// ([`reset`]), and the handle starts over at zero. Any other difference is ignored:
    /// the handle's own copy is the truth, and the next store puts it back.
    fn follow_reset(&self, offset: usize, own: &mut u32) {
        if *own != 0 && self.counter(offset).load(Ordering::Acquire) == 0 {
            *own = 0;
        }
    }
}

const fn padded(len: u32) -> u32 {
    (len + 7) & !7
}

/// Sets the counters of a ring to zero. Only the side that owns the memory (the host) does
/// this, while neither handle is in use. Handles made before the reset follow it: they see
/// their own counter at zero and start over.
///
/// # Safety
/// `base` points to at least [`RING_HEADER_SIZE`] writable bytes, aligned to 4.
pub unsafe fn reset(base: NonNull<u8>) {
    for offset in [HEAD, TAIL, WAKE] {
        // SAFETY: inside the header, per the caller.
        unsafe { (*(base.as_ptr().add(offset) as *const AtomicU32)).store(0, Ordering::SeqCst) };
    }
}

/// The writing side of a ring.
///
/// The producer keeps its own copy of `head` and never takes the shared one for true: the
/// consumer (from the host's view, an untrusted guest) can write anything there. It reads the
/// consumer's `tail` once per operation and checks it against its own `head`.
pub struct Producer {
    raw: Raw,
    head: u32,
}

impl Producer {
    /// # Safety
    /// `base` points to `RING_HEADER_SIZE + capacity` bytes of shared memory, aligned to 64,
    /// that stay mapped while the producer lives; no other producer of the ring exists.
    pub unsafe fn new(base: NonNull<u8>, capacity: u32) -> Self {
        // SAFETY: per the caller.
        let raw = unsafe { Raw::new(base, capacity) };
        let head = raw.counter(HEAD).load(Ordering::Acquire);
        Self { raw, head }
    }

    /// The bytes free for records (headers and padding included).
    pub fn free(&self) -> Result<u32, RingError> {
        let mut head = self.head;
        self.raw.follow_reset(HEAD, &mut head);
        let tail = self.raw.counter(TAIL).load(Ordering::Acquire);
        Ok(self.raw.capacity - self.raw.used(head, tail)?)
    }

    /// Writes one record. Returns whether the consumer asked to be woken, in which case the
    /// caller notifies it.
    pub fn push(&mut self, payload: &[u8]) -> Result<bool, RingError> {
        if payload.len() > MAX_RECORD as usize {
            return Err(RingError::TooLarge);
        }
        self.push_with(payload.len() as u32, |buf| buf.copy_from_slice(payload))
    }

    /// Writes one record of `len` bytes, filled in place by `fill`. Returns whether the
    /// consumer asked to be woken.
    ///
    /// `fill` gets one contiguous slice: the ring itself when the record does not wrap, else
    /// a scratch buffer that is then copied in. Without the `alloc` feature that buffer is on
    /// the stack and 4 KiB long, so a record that wraps and is longer fails with `TooLarge`.
    pub fn push_with(&mut self, len: u32, fill: impl FnOnce(&mut [u8])) -> Result<bool, RingError> {
        if len > MAX_RECORD || RECORD_HEADER + padded(len) > self.raw.capacity {
            return Err(RingError::TooLarge);
        }
        let need = RECORD_HEADER + padded(len);
        self.raw.follow_reset(HEAD, &mut self.head);
        let head = self.head;
        let tail = self.raw.counter(TAIL).load(Ordering::Acquire);
        if self.raw.capacity - self.raw.used(head, tail)? < need {
            return Err(RingError::Full);
        }
        let pos = head.wrapping_add(RECORD_HEADER);
        let start = (pos & (self.raw.capacity - 1)) as usize;
        if start + len as usize <= self.raw.capacity as usize {
            // SAFETY: contiguous inside the data area, not yet published. The consumer could
            // write here too, but only bytes it will read back itself.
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
        let mut header = [0u8; RECORD_HEADER as usize];
        header[..4].copy_from_slice(&len.to_le_bytes());
        self.raw.write_at(head, &header);
        self.head = head.wrapping_add(need);
        self.raw.counter(HEAD).store(self.head, Ordering::Release);
        fence(Ordering::SeqCst);
        Ok(self.raw.counter(WAKE).swap(0, Ordering::AcqRel) != 0)
    }
}

/// The reading side of a ring.
///
/// Like the [`Producer`], the consumer keeps its own copy of `tail`, reads the producer's
/// `head` once per operation and checks it, and copies each record out once: a producer that
/// rewrites the record while it is read can garble its own message, but not make the
/// consumer read outside the ring or see two different lengths.
pub struct Consumer {
    raw: Raw,
    tail: u32,
}

impl Consumer {
    /// # Safety
    /// As [`Producer::new`], for the one consumer of the ring.
    pub unsafe fn new(base: NonNull<u8>, capacity: u32) -> Self {
        // SAFETY: per the caller.
        let raw = unsafe { Raw::new(base, capacity) };
        let tail = raw.counter(TAIL).load(Ordering::Acquire);
        Self { raw, tail }
    }

    /// The bytes waiting, checked.
    fn used(&mut self) -> Result<u32, RingError> {
        self.raw.follow_reset(TAIL, &mut self.tail);
        let head = self.raw.counter(HEAD).load(Ordering::Acquire);
        self.raw.used(head, self.tail)
    }

    /// Whether a record is waiting.
    pub fn is_empty(&self) -> Result<bool, RingError> {
        let mut tail = self.tail;
        self.raw.follow_reset(TAIL, &mut tail);
        let head = self.raw.counter(HEAD).load(Ordering::Acquire);
        Ok(self.raw.used(head, tail)? == 0)
    }

    /// Reads the next record into `buf` and returns its length, or `None` when the ring is
    /// empty. A record longer than `buf` stays in the ring (`BufferTooSmall`).
    pub fn pop(&mut self, buf: &mut [u8]) -> Result<Option<usize>, RingError> {
        let used = self.used()?;
        if used == 0 {
            return Ok(None);
        }
        if used < RECORD_HEADER {
            return Err(RingError::Corrupt);
        }
        let tail = self.tail;
        let mut header = [0u8; RECORD_HEADER as usize];
        self.raw.read_at(tail, &mut header);
        let len = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        if len > MAX_RECORD || RECORD_HEADER + padded(len) > used {
            return Err(RingError::Corrupt);
        }
        if (len as usize) > buf.len() {
            return Err(RingError::BufferTooSmall(len));
        }
        self.raw.read_at(tail.wrapping_add(RECORD_HEADER), &mut buf[..len as usize]);
        self.tail = tail.wrapping_add(RECORD_HEADER + padded(len));
        self.raw.counter(TAIL).store(self.tail, Ordering::Release);
        Ok(Some(len as usize))
    }

    /// Asks the producer to notify on its next record. Returns `true` when a record arrived
    /// meanwhile, in which case the caller reads instead of sleeping.
    pub fn arm_wake(&mut self) -> Result<bool, RingError> {
        self.raw.counter(WAKE).store(1, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        if self.used()? != 0 {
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
    struct Block([u8; RING_HEADER_SIZE + 4096]);

    /// The memory both handles map. It is reached through the one raw pointer only: a
    /// reference to it would invalidate the pointers the handles hold, which Miri reports.
    struct Mem(NonNull<Block>);

    impl Mem {
        fn new() -> Self {
            Self(NonNull::new(Box::into_raw(Box::new(Block([0; RING_HEADER_SIZE + 4096])))).unwrap())
        }

        fn base(&self) -> NonNull<u8> {
            self.0.cast()
        }

        fn put(&self, offset: usize, value: u32) {
            assert!(offset + 4 <= size_of::<Block>());
            // SAFETY: inside the block, as just checked.
            unsafe { self.base().as_ptr().add(offset).cast::<[u8; 4]>().write(value.to_le_bytes()) };
        }

        fn get(&self, offset: usize) -> u32 {
            assert!(offset + 4 <= size_of::<Block>());
            // SAFETY: inside the block, as just checked.
            u32::from_le_bytes(unsafe { self.base().as_ptr().add(offset).cast::<[u8; 4]>().read() })
        }
    }

    impl Drop for Mem {
        fn drop(&mut self) {
            // SAFETY: the pointer came from `Box::into_raw`, and the tests use no handle after.
            drop(unsafe { Box::from_raw(self.0.as_ptr()) });
        }
    }

    fn ring() -> (Mem, Producer, Consumer) {
        let mem = Mem::new();
        let base = mem.base();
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
        for round in 0..if cfg!(miri) { 100u32 } else { 2000 } {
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
        let (mem, _p, mut c) = ring();
        mem.put(HEAD, 9000);
        let mut buf = [0u8; 16];
        assert_eq!(c.pop(&mut buf), Err(RingError::Corrupt));
    }

    /// The peer writes whatever it likes into the counters and the data: neither side reads
    /// outside the ring, and each keeps its own counter.
    #[test]
    fn malicious_peer_scribbles_counters() {
        let (mem, mut p, mut c) = ring();
        let base = mem.base();
        let mut buf = vec![0u8; 4096];
        p.push(b"hello").unwrap();
        // The consumer claims to have read more than was written: the producer refuses.
        mem.put(TAIL, 4000);
        assert_eq!(p.push(b"x"), Err(RingError::Corrupt));
        assert_eq!(p.free(), Err(RingError::Corrupt));
        // Its own counter, rewritten by the consumer, is not taken for true.
        mem.put(TAIL, 0);
        mem.put(HEAD, 1234);
        assert_eq!(p.free(), Ok(4096 - 16));
        p.push(b"world").unwrap();
        assert_eq!(mem.get(HEAD), 32);
        assert_eq!(c.pop(&mut buf), Ok(Some(5)));
        assert_eq!(&buf[..5], b"hello");
        // The producer claims a record longer than the ring, or longer than what it wrote.
        let mut c2 = unsafe { Consumer::new(base, 4096) };
        assert_eq!(mem.get(TAIL), 16);
        mem.put(256 + 16, 100_000);
        assert_eq!(c2.pop(&mut buf), Err(RingError::Corrupt));
        mem.put(256 + 16, 9);
        assert_eq!(c2.pop(&mut buf), Err(RingError::Corrupt));
        mem.put(256 + 16, 5);
        assert_eq!(c2.pop(&mut buf), Ok(Some(5)));
        assert_eq!(&buf[..5], b"world");
        // A consumer whose tail is rewritten keeps its own.
        mem.put(TAIL, 7);
        assert_eq!(c2.pop(&mut buf), Ok(None));
        assert!(c2.is_empty().unwrap());
        // Every value in every counter: errors, never a panic or a read out of bounds.
        for v in [1u32, 7, 8, 4095, 4096, 4097, u32::MAX, u32::MAX - 7, 0x8000_0000] {
            for offset in [HEAD, TAIL, WAKE] {
                mem.put(offset, v);
                let _ = c2.pop(&mut buf);
                let _ = c2.arm_wake();
                let _ = p.push(&[1u8; 300]);
                let _ = p.free();
            }
        }
    }

    #[test]
    fn handles_follow_a_reset() {
        let (mem, mut p, mut c) = ring();
        let base = mem.base();
        let mut buf = vec![0u8; 4096];
        for _ in 0..10 {
            p.push(&[3u8; 100]).unwrap();
            c.pop(&mut buf).unwrap().unwrap();
        }
        // Unread data is dropped by the reset; both handles start over at zero.
        p.push(&[4u8; 100]).unwrap();
        unsafe { reset(base) };
        assert_eq!(c.pop(&mut buf), Ok(None));
        assert_eq!(p.free(), Ok(4096));
        p.push(b"after").unwrap();
        assert_eq!(mem.get(HEAD), 16);
        assert_eq!(c.pop(&mut buf), Ok(Some(5)));
        assert_eq!(&buf[..5], b"after");
        assert_eq!(mem.get(TAIL), 16);
    }

    #[test]
    fn oversized_payload_is_too_large() {
        let (_mem, mut p, _c) = ring();
        assert_eq!(p.push(&vec![0u8; MAX_RECORD as usize + 1]), Err(RingError::TooLarge));
    }

    #[test]
    fn threads() {
        // Miri interprets every access; this many still wrap the ring.
        const RECORDS: u32 = if cfg!(miri) { 1_000 } else { 100_000 };
        let (mem, mut p, mut c) = ring();
        let producer = std::thread::spawn(move || {
            for i in 0u32..RECORDS {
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
        while i < RECORDS {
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
