//! A machine's screen, as the user interface and the headset viewer read it.
//!
//! Pictures come from one of two sources: QEMU's display (over RFB, [`crate::rfb`]), or the
//! guest agent's capture of a passed-through GPU's screen (through the CUBE device). While
//! the agent captures, QEMU's picture (the firmware's adapter, which goes dark once the GPU's
//! driver takes over) is held back, and shown again when the capture stops.
//!
//! Every change bumps the display's [`Signal`], which the interface awaits.

use crate::signal::Signal;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// The largest screen accepted from either source, per side.
pub const MAX_SIDE: u32 = 16384;

/// The guest's screen: BGRA, `width * 4` bytes a row, alpha always 255.
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Framebuffer {
    pub(crate) fn blank(width: u32, height: u32) -> Self {
        Self { width, height, pixels: vec![0; width as usize * height as usize * 4] }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if (self.width, self.height) != (width, height) {
            *self = Self::blank(width, height);
        }
    }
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
    signal: Arc<Signal>,
    source: AtomicU8,
    /// The source has sent at least one picture.
    has_picture: AtomicBool,
    /// QEMU's display connection is up.
    qemu_connected: AtomicBool,
}

impl Display {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            fb: Mutex::new(Framebuffer::blank(0, 0)),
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
        Some((self.generation(), fb.width, fb.height, fb.pixels.clone()))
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
        fb.resize(width, height);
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
        drop(fb);
        self.signal.notify();
        true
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
}
