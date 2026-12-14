//! An RFB (VNC) client for QEMU's display on a local Unix socket.
//!
//! Locally, uncompressed pixels are the fastest encoding: copying is cheaper than any
//! compression. The client asks for 32-bit BGRX, which is what the interface draws, and keeps
//! its own copy of QEMU's screen; after each update it copies just the changed rectangles
//! into the [`Display`]. QEMU's extensions are used for keys by scan code (independent of
//! keyboard layouts) and for resizing the guest's display to the window.

use crate::runtime::display::{Display, Framebuffer, MAX_SIDE, Order, Source};
use parking_lot::Mutex;
use std::io::{self, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const ENC_RAW: i32 = 0;
const ENC_COPYRECT: i32 = 1;
const ENC_DESKTOP_SIZE: i32 = -223;
const ENC_QEMU_EXTENDED_KEY: i32 = -258;
const ENC_EXTENDED_DESKTOP_SIZE: i32 = -308;

/// The pointer buttons of [`RfbClient::pointer`].
pub mod button {
    pub const LEFT: u8 = 1 << 0;
    pub const MIDDLE: u8 = 1 << 1;
    pub const RIGHT: u8 = 1 << 2;
    pub(super) const WHEEL_UP: u8 = 1 << 3;
    pub(super) const WHEEL_DOWN: u8 = 1 << 4;
    pub(super) const WHEEL_LEFT: u8 = 1 << 5;
    pub(super) const WHEEL_RIGHT: u8 = 1 << 6;
    /// Back and forward have no bits in RFB; QEMU maps none.
    pub const HELD: u8 = LEFT | MIDDLE | RIGHT;
}

/// The writing half of a connection: input and requests. The reading half runs on its own
/// thread until the connection ends.
pub struct RfbClient {
    stream: Mutex<UnixStream>,
    /// QEMU understood the extended key event: keys go by scan code.
    extended_keys: AtomicBool,
    /// QEMU can resize the guest's display.
    resizable: AtomicBool,
    /// The size of QEMU's screen, for update requests.
    size: Mutex<(u16, u16)>,
    buttons: Mutex<u8>,
    closed: AtomicBool,
}

fn read_u8(r: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

fn read_u16(r: &mut impl Read) -> io::Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}

fn read_u32(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn skip(r: &mut impl Read, n: u64) -> io::Result<()> {
    let copied = io::copy(&mut r.take(n), &mut io::sink())?;
    if copied < n { Err(io::ErrorKind::UnexpectedEof.into()) } else { Ok(()) }
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

impl RfbClient {
    /// Connects, and starts a thread that copies QEMU's screen into `display` until the
    /// connection ends; `on_end` runs then.
    pub fn connect(path: &Path, display: Arc<Display>, on_end: impl FnOnce(io::Error) + Send + 'static) -> io::Result<Arc<Self>> {
        let stream = UnixStream::connect(path)?;
        // The handshake is short; a QEMU that stops answering must not hang the caller.
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        // Input is small and QEMU reads it at once: a write that blocks longer means QEMU is
        // stuck, and the interface thread that sent it must not be.
        stream.set_write_timeout(Some(Duration::from_millis(500)))?;
        let mut r = BufReader::with_capacity(1 << 20, stream.try_clone()?);
        let mut w = stream.try_clone()?;

        // Version and security: "None" on a local socket that only this user can open.
        let mut version = [0u8; 12];
        r.read_exact(&mut version)?;
        if &version[..4] != b"RFB " {
            return Err(bad("not an RFB server"));
        }
        w.write_all(b"RFB 003.008\n")?;
        let count = read_u8(&mut r)?;
        if count == 0 {
            let len = read_u32(&mut r)?.min(4096);
            let mut reason = vec![0u8; len as usize];
            r.read_exact(&mut reason)?;
            return Err(bad(&format!("server refused the connection: {}", String::from_utf8_lossy(&reason))));
        }
        let mut types = vec![0u8; count as usize];
        r.read_exact(&mut types)?;
        if !types.contains(&1) {
            return Err(bad("server requires authentication"));
        }
        w.write_all(&[1])?;
        if read_u32(&mut r)? != 0 {
            return Err(bad("security handshake failed"));
        }
        w.write_all(&[1])?; // shared
        let width = read_u16(&mut r)?;
        let height = read_u16(&mut r)?;
        if u32::from(width) > MAX_SIDE || u32::from(height) > MAX_SIDE {
            return Err(bad("screen too large"));
        }
        skip(&mut r, 16)?;
        let name_len = read_u32(&mut r)?;
        skip(&mut r, name_len.min(1 << 16) as u64)?;

        // 32 bits, little-endian, true colour, red at bit 16: bytes B, G, R, X.
        let mut msg = vec![0u8, 0, 0, 0, 32, 24, 0, 1];
        msg.extend_from_slice(&255u16.to_be_bytes());
        msg.extend_from_slice(&255u16.to_be_bytes());
        msg.extend_from_slice(&255u16.to_be_bytes());
        msg.extend_from_slice(&[16, 8, 0, 0, 0, 0]);
        let encodings = [ENC_COPYRECT, ENC_RAW, ENC_EXTENDED_DESKTOP_SIZE, ENC_DESKTOP_SIZE, ENC_QEMU_EXTENDED_KEY];
        msg.extend_from_slice(&[2, 0]);
        msg.extend_from_slice(&(encodings.len() as u16).to_be_bytes());
        for e in encodings {
            msg.extend_from_slice(&e.to_be_bytes());
        }
        w.write_all(&msg)?;
        // Updates may be far apart while the guest's screen does not change.
        stream.set_read_timeout(None)?;

        let client = Arc::new(Self {
            stream: Mutex::new(stream),
            extended_keys: AtomicBool::new(false),
            resizable: AtomicBool::new(false),
            size: Mutex::new((width, height)),
            buttons: Mutex::new(0),
            closed: AtomicBool::new(false),
        });
        client.request_update(false)?;
        let reader = client.clone();
        std::thread::Builder::new().name("rfb-reader".into()).spawn(move || {
            let mut fb = Framebuffer::blank(width.into(), height.into());
            let result = read_loop(&mut r, &reader, &display, &mut fb);
            reader.closed.store(true, Ordering::Release);
            on_end(result.err().unwrap_or_else(|| io::ErrorKind::UnexpectedEof.into()));
        })?;
        Ok(client)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        let mut stream = self.stream.lock();
        let result = stream.write_all(bytes);
        if result.is_err() {
            // A write that failed or timed out may have sent part of a message, after which
            // the stream means nothing: end the connection, and the display reconnects.
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        result
    }

    fn request_update(&self, incremental: bool) -> io::Result<()> {
        let (w, h) = *self.size.lock();
        let mut msg = vec![3, incremental as u8, 0, 0, 0, 0];
        msg.extend_from_slice(&w.to_be_bytes());
        msg.extend_from_slice(&h.to_be_bytes());
        self.send(&msg)
    }

    /// Asks for the whole screen again (after the agent's capture stopped).
    pub fn refresh(&self) -> io::Result<()> {
        self.request_update(false)
    }

    /// A key: its set-1 scan code (with whether it has the 0xE0 prefix), and the X keysym it
    /// types, for servers without scan codes.
    pub fn key(&self, scancode: Option<(u8, bool)>, keysym: u32, down: bool) -> io::Result<()> {
        if self.extended_keys.load(Ordering::Relaxed)
            && let Some((code, extended)) = scancode
        {
            let qnum = code as u32 | if extended { 0x80 } else { 0 };
            let mut msg = vec![255, 0];
            msg.extend_from_slice(&(down as u16).to_be_bytes());
            msg.extend_from_slice(&keysym.to_be_bytes());
            msg.extend_from_slice(&qnum.to_be_bytes());
            return self.send(&msg);
        }
        if keysym == 0 {
            return Ok(());
        }
        let mut msg = vec![4, down as u8, 0, 0];
        msg.extend_from_slice(&keysym.to_be_bytes());
        self.send(&msg)
    }

    fn pointer_raw(&self, buttons: u8, x: u16, y: u16) -> io::Result<()> {
        let mut msg = vec![5, buttons];
        msg.extend_from_slice(&x.to_be_bytes());
        msg.extend_from_slice(&y.to_be_bytes());
        self.send(&msg)
    }

    /// The pointer moved to (x, y) in screen pixels, with `buttons` ([`button`]) held.
    pub fn pointer(&self, x: u32, y: u32, buttons: u8) -> io::Result<()> {
        let buttons = buttons & button::HELD;
        *self.buttons.lock() = buttons;
        self.pointer_raw(buttons, x.min(u16::MAX as u32) as u16, y.min(u16::MAX as u32) as u16)
    }

    /// Wheel notches at (x, y): negative `dy` is up, negative `dx` left.
    pub fn scroll(&self, x: u32, y: u32, dx: i32, dy: i32) -> io::Result<()> {
        let held = *self.buttons.lock() & button::HELD;
        let (x, y) = (x.min(u16::MAX as u32) as u16, y.min(u16::MAX as u32) as u16);
        let click = |b: u8, n: i32| -> io::Result<()> {
            for _ in 0..n.unsigned_abs().min(10) {
                self.pointer_raw(held | b, x, y)?;
                self.pointer_raw(held, x, y)?;
            }
            Ok(())
        };
        click(if dy < 0 { button::WHEEL_UP } else { button::WHEEL_DOWN }, dy)?;
        click(if dx < 0 { button::WHEEL_LEFT } else { button::WHEEL_RIGHT }, dx)
    }

    /// Asks QEMU to resize the guest's display (the guest's driver must follow it).
    pub fn resize(&self, width: u32, height: u32) -> io::Result<()> {
        if !self.resizable.load(Ordering::Relaxed) || width == 0 || height == 0 {
            return Ok(());
        }
        let (w, h) = (width.min(8192) as u16, height.min(8192) as u16);
        let mut msg = vec![251, 0];
        msg.extend_from_slice(&w.to_be_bytes());
        msg.extend_from_slice(&h.to_be_bytes());
        msg.extend_from_slice(&[1, 0]);
        msg.extend_from_slice(&0u32.to_be_bytes());
        msg.extend_from_slice(&[0, 0, 0, 0]);
        msg.extend_from_slice(&w.to_be_bytes());
        msg.extend_from_slice(&h.to_be_bytes());
        msg.extend_from_slice(&0u32.to_be_bytes());
        self.send(&msg)
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.stream.lock().shutdown(std::net::Shutdown::Both);
    }
}

/// Makes the copy of QEMU's screen `width`×`height`; returns whether its size changed.
fn resize_fb(client: &RfbClient, fb: &mut Framebuffer, width: u32, height: u32) -> io::Result<bool> {
    if (fb.width, fb.height) == (width, height) {
        return Ok(false);
    }
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(bad("screen too large"));
    }
    *fb = Framebuffer::blank(width, height);
    *client.size.lock() = (width as u16, height as u16);
    Ok(true)
}

fn read_loop(r: &mut impl Read, client: &RfbClient, display: &Display, fb: &mut Framebuffer) -> io::Result<()> {
    let mut damage: Vec<(u32, u32, u32, u32)> = Vec::new();
    loop {
        match read_u8(r)? {
            0 => {
                skip(r, 1)?;
                let rects = read_u16(r)?;
                let mut resized = false;
                damage.clear();
                for _ in 0..rects {
                    let x = read_u16(r)? as usize;
                    let y = read_u16(r)? as usize;
                    let w = read_u16(r)? as usize;
                    let h = read_u16(r)? as usize;
                    let encoding = read_u32(r)? as i32;
                    let (fw, fh) = (fb.width as usize, fb.height as usize);
                    let inside = x + w <= fw && y + h <= fh;
                    match encoding {
                        ENC_RAW => {
                            let stride = fw * 4;
                            for line in 0..h {
                                if inside {
                                    let at = (y + line) * stride + x * 4;
                                    r.read_exact(&mut fb.pixels[at..at + w * 4])?;
                                } else {
                                    // Outside the screen: a server bug; read past it.
                                    skip(r, w as u64 * 4)?;
                                }
                            }
                            if inside {
                                damage.push((x as u32, y as u32, w as u32, h as u32));
                            }
                        }
                        ENC_COPYRECT => {
                            let sx = read_u16(r)? as usize;
                            let sy = read_u16(r)? as usize;
                            if inside && sx + w <= fw && sy + h <= fh {
                                let stride = fw * 4;
                                let mut copy = |line: usize| {
                                    let src = (sy + line) * stride + sx * 4;
                                    let dst = (y + line) * stride + x * 4;
                                    fb.pixels.copy_within(src..src + w * 4, dst);
                                };
                                if sy < y {
                                    (0..h).rev().for_each(&mut copy)
                                } else {
                                    (0..h).for_each(&mut copy)
                                }
                                damage.push((x as u32, y as u32, w as u32, h as u32));
                            }
                        }
                        ENC_DESKTOP_SIZE => resized |= resize_fb(client, fb, w as u32, h as u32)?,
                        ENC_EXTENDED_DESKTOP_SIZE => {
                            client.resizable.store(true, Ordering::Relaxed);
                            let screens = read_u8(r)?;
                            skip(r, 3 + 16 * screens as u64)?;
                            // x is the reason, y the status. The size is the screen's
                            // current one, also when a request of ours was refused.
                            if w > 0 && h > 0 {
                                resized |= resize_fb(client, fb, w as u32, h as u32)?;
                            }
                        }
                        ENC_QEMU_EXTENDED_KEY => client.extended_keys.store(true, Ordering::Relaxed),
                        other => return Err(bad(&format!("unexpected encoding {other}"))),
                    }
                }
                if resized {
                    // A blank screen of the new size, until the full update fills it.
                    damage.clear();
                } else if !damage.is_empty() || !display.has_picture() {
                    display.publish(Source::Qemu, fb.width, fb.height, fb.width as usize * 4, Order::Bgrx, &fb.pixels, &damage);
                }
                client.request_update(!resized)?;
            }
            1 => {
                skip(r, 3)?;
                let n = read_u16(r)?;
                skip(r, n as u64 * 6)?;
            }
            2 => {}
            3 => {
                skip(r, 3)?;
                let len = read_u32(r)?;
                skip(r, len as u64)?;
            }
            other => return Err(bad(&format!("unexpected server message {other}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::time::Instant;

    /// A fake server: handshake, one raw rectangle, one copy, then a key.
    #[test]
    fn handshake_and_updates() {
        let dir = std::env::temp_dir().join(format!("vcube-rfb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vnc.sock");
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.write_all(b"RFB 003.008\n").unwrap();
            let mut v = [0u8; 12];
            s.read_exact(&mut v).unwrap();
            s.write_all(&[1, 1]).unwrap();
            let mut sec = [0u8; 1];
            s.read_exact(&mut sec).unwrap();
            assert_eq!(sec[0], 1);
            s.write_all(&0u32.to_be_bytes()).unwrap();
            let mut shared = [0u8; 1];
            s.read_exact(&mut shared).unwrap();
            let mut init = Vec::new();
            init.extend_from_slice(&4u16.to_be_bytes());
            init.extend_from_slice(&2u16.to_be_bytes());
            init.extend_from_slice(&[0; 16]);
            init.extend_from_slice(&4u32.to_be_bytes());
            init.extend_from_slice(b"test");
            s.write_all(&init).unwrap();
            // SetPixelFormat (20) + SetEncodings (4 + 5*4) + FramebufferUpdateRequest (10).
            let mut client_msgs = [0u8; 20 + 24 + 10];
            s.read_exact(&mut client_msgs).unwrap();
            assert_eq!(client_msgs[0], 0);
            assert_eq!(client_msgs[20], 2);
            assert_eq!(client_msgs[44], 3);
            let mut up = vec![0u8, 0];
            up.extend_from_slice(&3u16.to_be_bytes());
            for v in [0u16, 0, 2, 1] {
                up.extend_from_slice(&v.to_be_bytes());
            }
            up.extend_from_slice(&ENC_RAW.to_be_bytes());
            up.extend_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
            for v in [2u16, 1, 2, 1] {
                up.extend_from_slice(&v.to_be_bytes());
            }
            up.extend_from_slice(&ENC_COPYRECT.to_be_bytes());
            up.extend_from_slice(&0u16.to_be_bytes());
            up.extend_from_slice(&0u16.to_be_bytes());
            up.extend_from_slice(&[0; 8]);
            up.extend_from_slice(&ENC_QEMU_EXTENDED_KEY.to_be_bytes());
            s.write_all(&up).unwrap();
            let mut req = [0u8; 10];
            s.read_exact(&mut req).unwrap();
            assert_eq!(req[..2], [3, 1]);
            let mut key = [0u8; 12];
            s.read_exact(&mut key).unwrap();
            assert_eq!(key[..4], [255, 0, 0, 1]);
            assert_eq!(u32::from_be_bytes(key[8..12].try_into().unwrap()), 0x1E);
        });
        let display = Display::new();
        let (ended_tx, ended) = std::sync::mpsc::channel();
        let client = RfbClient::connect(&path, display.clone(), move |e| ended_tx.send(e.kind()).unwrap()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !display.has_picture() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let (_, w, h, px) = display.snapshot().unwrap();
        assert_eq!((w, h), (4, 2));
        assert_eq!(&px[..8], &[1, 2, 3, 255, 4, 5, 6, 255]);
        assert_eq!(&px[24..32], &[1, 2, 3, 255, 4, 5, 6, 255]);
        client.key(Some((0x1E, false)), 'a' as u32, true).unwrap();
        server.join().unwrap();
        ended.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(client.is_closed());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
