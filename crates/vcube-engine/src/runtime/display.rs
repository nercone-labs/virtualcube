//! A machine's screen, as the user interface and the headset viewer read it.
//!
//! Pictures come from one of two sources: QEMU's display (over RFB, [`crate::runtime::rfb`]), or the
//! guest agent's capture of a passed-through GPU's screen (through the CUBE device). While
//! the agent captures, QEMU's picture (the firmware's adapter, which goes dark once the GPU's
//! driver takes over) is held back, and shown again when the capture stops.
//!
//! Every change bumps the display's [`Signal`]. A display made with [`Display::shared`] keeps
//! its picture in a shared memory file ([`crate::runtime::screen`]) that clients map, and
//! remembers which parts changed, so a client redraws only those ([`Display::wait_frame`]).

use crate::runtime::screen::ShmPixels;
use crate::runtime::signal::Signal;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// The largest screen accepted from either source, per side.
pub const MAX_SIDE: u32 = 16384;

/// Where a framebuffer's pixels are.
pub enum Pixels {
    Heap(Vec<u8>),
    Shared(ShmPixels),
}

impl Deref for Pixels {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Heap(v) => v,
            Self::Shared(s) => s.pixels(),
        }
    }
}

impl DerefMut for Pixels {
    fn deref_mut(&mut self) -> &mut [u8] {
        match self {
            Self::Heap(v) => v,
            Self::Shared(s) => s.pixels_mut(),
        }
    }
}

/// The guest's screen: BGRA, `width * 4` bytes a row, alpha always 255.
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
}

impl Framebuffer {
    pub(crate) fn blank(width: u32, height: u32) -> Self {
        Self { width, height, pixels: Pixels::Heap(vec![0; width as usize * height as usize * 4]) }
    }

    /// The shared memory file, for a shared framebuffer.
    pub fn shm_path(&self) -> Option<&Path> {
        match &self.pixels {
            Pixels::Shared(s) => Some(s.path()),
            Pixels::Heap(_) => None,
        }
    }
}

/// The number of changes so far, and the rectangles of the last ones by number.
type DamageLog = (u64, VecDeque<(u64, Vec<[u32; 4]>)>);

/// How many changes [`Display::wait_frame`] remembers the damage of.
const DAMAGE_LOG: usize = 32;

/// A picture for a client: what changed since the one it has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameInfo {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub shm: Option<PathBuf>,
    /// Changed rectangles since the client's; empty for everything.
    pub damage: Vec<[u32; 4]>,
    pub agent: bool,
    pub ready: bool,
    pub closed: bool,
}

/// Where the picture comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Source {
    /// QEMU's display.
    Qemu = 0,
    /// The guest agent's capture.
    Agent = 1,
}

/// How a pixel's bytes are ordered in a source buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// B, G, R, X: what the framebuffer holds.
    Bgrx,
    /// R, G, B, X.
    Rgbx,
}

pub struct Display {
    fb: Mutex<Framebuffer>,
    /// Where shared framebuffers are made; `None` keeps the picture in this process only.
    shared_dir: Option<PathBuf>,
    /// Bumped with every change of the picture, under the framebuffer's lock, with the
    /// damage of each of the last changes. A resize or a change of source clears it.
    damage: Mutex<DamageLog>,
    signal: Arc<Signal>,
    source: AtomicU8,
    /// The source has sent at least one picture.
    has_picture: AtomicBool,
    /// QEMU's display connection is up.
    qemu_connected: AtomicBool,
}

impl Display {
    pub fn new() -> Arc<Self> {
        Self::make(None)
    }

    /// A display whose picture is in shared memory files in `dir`.
    pub fn shared(dir: &Path) -> Arc<Self> {
        Self::make(Some(dir.to_owned()))
    }

    fn make(shared_dir: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            fb: Mutex::new(Framebuffer::blank(0, 0)),
            shared_dir,
            damage: Mutex::new((0, VecDeque::new())),
            signal: Signal::new(),
            source: AtomicU8::new(Source::Qemu as u8),
            has_picture: AtomicBool::new(false),
            qemu_connected: AtomicBool::new(false),
        })
    }

    /// Bumped on every change of the picture or of the display's state.
    pub fn signal(&self) -> &Arc<Signal> {
        &self.signal
    }

    /// Increments with every change; a reader redraws when it differs from what it drew.
    pub fn generation(&self) -> u64 {
        self.signal.seq()
    }

    pub fn source(&self) -> Source {
        if self.source.load(Ordering::Acquire) == Source::Agent as u8 { Source::Agent } else { Source::Qemu }
    }

    /// Whether there is a picture to show.
    pub fn has_picture(&self) -> bool {
        self.has_picture.load(Ordering::Acquire)
    }

    pub fn qemu_connected(&self) -> bool {
        self.qemu_connected.load(Ordering::Acquire)
    }

    pub(crate) fn set_qemu_connected(&self, connected: bool) {
        self.qemu_connected.store(connected, Ordering::Release);
        self.signal.notify();
    }

    /// The screen's size in pixels (0×0 before the first picture).
    pub fn size(&self) -> (u32, u32) {
        let fb = self.fb.lock();
        (fb.width, fb.height)
    }

    /// Calls `f` with the picture: width, height and BGRA pixels.
    pub fn with_frame<R>(&self, f: impl FnOnce(u32, u32, &[u8]) -> R) -> R {
        let fb = self.fb.lock();
        f(fb.width, fb.height, &fb.pixels)
    }

    /// A copy of the picture, with the generation it is of, or `None` before the first.
    pub fn snapshot(&self) -> Option<(u64, u32, u32, Vec<u8>)> {
        let fb = self.fb.lock();
        if fb.width == 0 || fb.height == 0 || !self.has_picture() {
            return None;
        }
        // The generation is read under the lock, so the copy is at least that new.
        Some((self.generation(), fb.width, fb.height, fb.pixels.to_vec()))
    }

    /// A small copy of the picture that fits in `max_w`×`max_h`, for previews.
    pub fn thumbnail(&self, max_w: u32, max_h: u32) -> Option<(u32, u32, Vec<u8>)> {
        let fb = self.fb.lock();
        if fb.width == 0 || fb.height == 0 || !self.has_picture() {
            return None;
        }
        let scale = (max_w as f32 / fb.width as f32).min(max_h as f32 / fb.height as f32).min(1.0);
        let (w, h) = (((fb.width as f32 * scale) as u32).max(1), ((fb.height as f32 * scale) as u32).max(1));
        let mut out = vec![0u8; (w * h * 4) as usize];
        // Each output pixel averages a 2×2 sample of its source area: cheap, and much less
        // shimmering than picking one pixel.
        let (sx, sy) = (fb.width as f32 / w as f32, fb.height as f32 / h as f32);
        let stride = fb.width as usize * 4;
        for y in 0..h as usize {
            let y0 = ((y as f32 + 0.25) * sy) as usize;
            let y1 = (((y as f32 + 0.75) * sy) as usize).min(fb.height as usize - 1);
            for x in 0..w as usize {
                let x0 = ((x as f32 + 0.25) * sx) as usize;
                let x1 = (((x as f32 + 0.75) * sx) as usize).min(fb.width as usize - 1);
                let at = |xx: usize, yy: usize| &fb.pixels[yy * stride + xx * 4..][..4];
                let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
                let o = &mut out[(y * w as usize + x) * 4..][..4];
                for i in 0..3 {
                    o[i] = ((a[i] as u16 + b[i] as u16 + c[i] as u16 + d[i] as u16) / 4) as u8;
                }
                o[3] = 255;
            }
        }
        Some((w, h, out))
    }

    /// Makes `source` the one shown. Returns whether it changed.
    pub(crate) fn set_source(&self, source: Source) -> bool {
        let changed = self.source.swap(source as u8, Ordering::AcqRel) != source as u8;
        if changed {
            self.has_picture.store(false, Ordering::Release);
            self.record(None);
            self.signal.notify();
        }
        changed
    }

    /// Copies rectangles of `src` (a whole `width`×`height` screen of `stride`-byte rows) into
    /// the picture, when `source` is the one shown. A rectangle of `None` copies everything.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn publish(&self, source: Source, width: u32, height: u32, stride: usize, order: Order, src: &[u8], rects: &[(u32, u32, u32, u32)]) -> bool {
        if self.source() != source || width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return false;
        }
        let row_bytes = width as usize * 4;
        if stride < row_bytes || src.len() < stride * (height as usize - 1) + row_bytes {
            return false;
        }
        let mut fb = self.fb.lock();
        let resized = (fb.width, fb.height) != (width, height);
        if resized {
            *fb = self.alloc(width, height);
        }
        let full = [(0, 0, width, height)];
        let rects = if resized || rects.is_empty() || !self.has_picture() { &full[..] } else { rects };
        let dst_stride = row_bytes;
        for &(x, y, w, h) in rects {
            // Clip to the screen; a source may describe damage loosely.
            let (x, y) = (x.min(width), y.min(height));
            let (w, h) = (w.min(width - x) as usize, h.min(height - y) as usize);
            if w == 0 || h == 0 {
                continue;
            }
            for line in y as usize..y as usize + h {
                let s = &src[line * stride + x as usize * 4..][..w * 4];
                let d = &mut fb.pixels[line * dst_stride + x as usize * 4..][..w * 4];
                copy_pixels(s, d, order);
            }
        }
        self.has_picture.store(true, Ordering::Release);
        let full = std::ptr::eq(rects, &full[..]);
        self.record(if full { None } else { Some(rects.iter().map(|&(x, y, w, h)| [x, y, w, h]).collect()) });
        if let Pixels::Shared(s) = &fb.pixels {
            s.publish();
        }
        drop(fb);
        self.signal.notify();
        true
    }

    /// A blank framebuffer of this size, shared when the display is.
    fn alloc(&self, width: u32, height: u32) -> Framebuffer {
        if let Some(dir) = &self.shared_dir {
            match ShmPixels::create(dir, width, height) {
                Ok(shm) => return Framebuffer { width, height, pixels: Pixels::Shared(shm) },
                Err(e) => log::warn!("cannot share the screen in {}: {e}; clients will not see it", dir.display()),
            }
        }
        Framebuffer::blank(width, height)
    }

    /// Records a change of the picture: these rectangles, or with `None` all of it.
    fn record(&self, rects: Option<Vec<[u32; 4]>>) {
        let mut d = self.damage.lock();
        d.0 += 1;
        let seq = d.0;
        match rects {
            Some(r) => {
                d.1.push_back((seq, r));
                if d.1.len() > DAMAGE_LOG {
                    d.1.pop_front();
                }
            }
            None => d.1.clear(),
        }
        // A cleared log marks the full change by where it starts.
        if d.1.is_empty() {
            d.1.push_back((seq, Vec::new()));
        }
    }

    /// The picture's number of changes.
    pub fn frame_seq(&self) -> u64 {
        self.damage.lock().0
    }

    /// The picture as it is now, with what changed since `after` (`0` for a client that has
    /// nothing yet).
    pub fn frame_since(&self, after: u64) -> FrameInfo {
        let fb = self.fb.lock();
        let d = self.damage.lock();
        let seq = d.0;
        // The log holds every change after its first entry's: when it reaches back to the
        // client's picture, the damage is what it lists since then (an entry without
        // rectangles was a full change); else everything changed. When `seq == after`,
        // nothing did.
        let mut damage: Vec<[u32; 4]> = Vec::new();
        let known = after > 0 && after < seq && d.1.front().is_some_and(|(first, _)| *first <= after + 1);
        if known {
            let newer = || d.1.iter().filter(|(s, _)| *s > after);
            if !newer().any(|(_, r)| r.is_empty()) {
                damage = newer().flat_map(|(_, r)| r.iter().copied()).collect();
                coalesce(&mut damage, fb.width, fb.height);
            }
        }
        FrameInfo {
            seq,
            width: fb.width,
            height: fb.height,
            shm: fb.shm_path().map(Path::to_owned),
            damage,
            agent: self.source() == Source::Agent,
            ready: self.has_picture() && fb.width > 0,
            closed: self.signal.is_closed(),
        }
    }

    /// Waits up to `timeout` for a picture newer than `after`, then returns the picture as
    /// it is (the same one, when nothing changed in time).
    pub fn wait_frame(&self, after: u64, timeout: std::time::Duration) -> FrameInfo {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let seen = self.signal.seq();
            if self.frame_seq() != after || self.signal.is_closed() {
                return self.frame_since(after);
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return self.frame_since(after);
            }
            self.signal.wait_changed(seen, left);
        }
    }

    /// Closes the display: waiters return, and say it is closed.
    pub fn close(&self) {
        self.signal.close();
    }
}

/// Merges many small rectangles into their bounding box when there are too many to be
/// worth sending one by one.
fn coalesce(rects: &mut Vec<[u32; 4]>, width: u32, height: u32) {
    if rects.len() <= 16 {
        return;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for r in rects.iter() {
        x0 = x0.min(r[0]);
        y0 = y0.min(r[1]);
        x1 = x1.max(r[0].saturating_add(r[2]));
        y1 = y1.max(r[1].saturating_add(r[3]));
    }
    let (x1, y1) = (x1.min(width), y1.min(height));
    rects.clear();
    if x1 > x0 && y1 > y0 {
        rects.push([x0, y0, x1 - x0, y1 - y0]);
    }
}

/// Copies pixels, reordering them to BGRA and making them opaque.
fn copy_pixels(src: &[u8], dst: &mut [u8], order: Order) {
    let (s, _) = src.as_chunks::<4>();
    let (d, _) = dst.as_chunks_mut::<4>();
    match order {
        Order::Bgrx => {
            for (d, s) in d.iter_mut().zip(s) {
                *d = [s[0], s[1], s[2], 255];
            }
        }
        Order::Rgbx => {
            for (d, s) in d.iter_mut().zip(s) {
                *d = [s[2], s[1], s[0], 255];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_rects_sources_and_thumbnails() {
        let d = Display::new();
        assert!(d.snapshot().is_none());
        // 2×2 RGBX, rows padded to 12 bytes.
        let src = [1, 2, 3, 0, 4, 5, 6, 0, 9, 9, 9, 9, 7, 8, 9, 0, 10, 11, 12, 0, 9, 9, 9, 9];
        assert!(d.publish(Source::Qemu, 2, 2, 12, Order::Rgbx, &src, &[]));
        let (_, w, h, px) = d.snapshot().unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(&px[..8], &[3, 2, 1, 255, 6, 5, 4, 255]);
        // Only the damaged pixel changes.
        let src2 = [0u8; 24];
        assert!(d.publish(Source::Qemu, 2, 2, 12, Order::Bgrx, &src2, &[(1, 1, 5, 5)]));
        let (_, _, _, px) = d.snapshot().unwrap();
        assert_eq!(&px[..4], &[3, 2, 1, 255]);
        assert_eq!(&px[12..16], &[0, 0, 0, 255]);
        // The agent takes over: QEMU's pictures are held back.
        assert!(d.set_source(Source::Agent));
        assert!(!d.publish(Source::Qemu, 2, 2, 12, Order::Bgrx, &src2, &[]));
        assert!(d.snapshot().is_none());
        assert!(d.publish(Source::Agent, 2, 2, 8, Order::Bgrx, &src2[..16], &[]));
        let (w, h, t) = d.thumbnail(1, 1).unwrap();
        assert_eq!((w, h, t.len()), (1, 1, 4));
        // Short or oversized input is refused.
        assert!(!d.publish(Source::Agent, 4, 4, 16, Order::Bgrx, &src2, &[]));
        assert!(!d.publish(Source::Agent, MAX_SIDE + 1, 1, (MAX_SIDE as usize + 1) * 4, Order::Bgrx, &[], &[]));
    }

    #[test]
    fn shared_frames_and_damage() {
        let dir = std::env::temp_dir().join(format!("vcube-display-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = Display::shared(&dir);
        let src = vec![7u8; 4 * 4 * 4];
        assert!(d.publish(Source::Qemu, 4, 4, 16, Order::Bgrx, &src, &[]));
        let f = d.frame_since(0);
        assert!(f.ready && f.damage.is_empty() && f.shm.is_some());
        let shm = f.shm.clone().unwrap();
        let bytes = std::fs::read(&shm).unwrap();
        assert_eq!(&bytes[..4], b"VCSC");
        assert_eq!(bytes[4096], 7);
        assert!(d.publish(Source::Qemu, 4, 4, 16, Order::Bgrx, &src, &[(1, 1, 1, 1)]));
        assert!(d.publish(Source::Qemu, 4, 4, 16, Order::Bgrx, &src, &[(2, 2, 1, 1)]));
        let g = d.frame_since(f.seq);
        assert_eq!(g.damage, [[1, 1, 1, 1], [2, 2, 1, 1]]);
        assert_eq!(g.shm, f.shm);
        // Nothing new: the wait times out with the same picture.
        let h = d.wait_frame(g.seq, std::time::Duration::from_millis(20));
        assert_eq!(h.seq, g.seq);
        // A resize makes a new file and a full update.
        assert!(d.publish(Source::Qemu, 8, 4, 32, Order::Bgrx, &[0u8; 8 * 4 * 4], &[(0, 0, 1, 1)]));
        let r = d.frame_since(g.seq);
        assert!(r.damage.is_empty() && r.shm != f.shm && r.width == 8);
        assert!(!shm.exists());
        d.close();
        assert!(d.wait_frame(r.seq, std::time::Duration::from_secs(5)).closed);
        drop(d);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
