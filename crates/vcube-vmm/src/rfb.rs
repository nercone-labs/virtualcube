//! An RFB (VNC) client for QEMU's display on a local Unix socket.
//!
//! Locally, uncompressed pixels are the fastest encoding: copying is cheaper than any
//! compression. The client asks for 32-bit BGRX, which is what the UI draws, so a rectangle
//! goes from the socket into the framebuffer with one copy. QEMU's extensions are used for
//! keys by scan code (independent of keyboard layouts) and for resizing the guest's display
//! to the window.

use cube_protocol::keymap;
use parking_lot::Mutex;
use std::io::{self, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const ENC_RAW: i32 = 0;
const ENC_COPYRECT: i32 = 1;
const ENC_DESKTOP_SIZE: i32 = -223;
const ENC_QEMU_EXTENDED_KEY: i32 = -258;
const ENC_EXTENDED_DESKTOP_SIZE: i32 = -308;

/// The guest's screen.
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    /// BGRA, `width * 4` bytes a row, alpha always 255.
    pub pixels: Vec<u8>,
}

/// State shared by the reader thread and the UI.
pub struct Display {
    pub framebuffer: Mutex<Framebuffer>,
    /// Increments with every change; the UI redraws when it differs from what it drew.
    pub generation: AtomicU64,
    pub connected: AtomicBool,
    /// QEMU understood the extended key event: keys go by scan code.
    extended_keys: AtomicBool,
    /// QEMU can resize the guest's display.
    resizable: AtomicBool,
}

impl Display {
    /// A blank display, for frames that come another way (the CUBE device's capture).
    pub fn new(width: u32, height: u32) -> Arc<Self> {
        Arc::new(Self {
            framebuffer: Mutex::new(Framebuffer { width, height, pixels: vec![0; (width * height * 4) as usize] }),
            generation: AtomicU64::new(1),
            connected: AtomicBool::new(true),
            extended_keys: AtomicBool::new(false),
            resizable: AtomicBool::new(false),
        })
    }

    /// Replaces the whole picture with `rows` of `stride` bytes, BGRX.
    pub fn replace(&self, width: u32, height: u32, stride: usize, data: &[u8]) {
        let mut fb = self.framebuffer.lock();
        if fb.width != width || fb.height != height {
            fb.width = width;
            fb.height = height;
            fb.pixels = vec![0; (width * height * 4) as usize];
        }
        let row = width as usize * 4;
        for (y, dst) in fb.pixels.chunks_exact_mut(row).enumerate() {
            let Some(src) = data.get(y * stride..y * stride + row) else { break };
            dst.copy_from_slice(src);
            for px in dst.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
        drop(fb);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// The writing half: input and requests.
pub struct RfbClient {
    stream: Mutex<UnixStream>,
    pub display: Arc<Display>,
    buttons: Mutex<u8>,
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
    io::copy(&mut r.take(n), &mut io::sink()).map(|_| ())
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

impl RfbClient {
    /// Connects and starts the reader thread.
    pub fn connect(path: &Path) -> io::Result<Arc<Self>> {
        let stream = UnixStream::connect(path)?;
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
            let len = read_u32(&mut r)?;
            skip(&mut r, len as u64)?;
            return Err(bad("server refused the connection"));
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
        let width = read_u16(&mut r)? as u32;
        let height = read_u16(&mut r)? as u32;
        skip(&mut r, 16)?;
        let name_len = read_u32(&mut r)?;
        skip(&mut r, name_len as u64)?;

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

        let display = Display::new(width, height);
        let client = Arc::new(Self { stream: Mutex::new(stream), display: display.clone(), buttons: Mutex::new(0) });
        client.request_update(false)?;
        let writer = client.clone();
        std::thread::Builder::new().name("rfb-reader".into()).spawn(move || {
            if let Err(e) = read_loop(&mut r, &writer) {
                log::info!("display connection ended: {e}");
            }
            writer.display.connected.store(false, Ordering::SeqCst);
            writer.display.generation.fetch_add(1, Ordering::SeqCst);
        })?;
        Ok(client)
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        self.stream.lock().write_all(bytes)
    }

    fn request_update(&self, incremental: bool) -> io::Result<()> {
        let fb = self.display.framebuffer.lock();
        let (w, h) = (fb.width as u16, fb.height as u16);
        drop(fb);
        let mut msg = vec![3, incremental as u8, 0, 0, 0, 0];
        msg.extend_from_slice(&w.to_be_bytes());
        msg.extend_from_slice(&h.to_be_bytes());
        self.send(&msg)
    }

    /// A key, by its evdev code ([`keymap`]).
    pub fn key(&self, evdev: u16, keysym: u32, down: bool) -> io::Result<()> {
        if self.display.extended_keys.load(Ordering::Relaxed)
            && let Some((code, extended)) = keymap::scancode_from_evdev(evdev)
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

    /// The pointer moved to (x, y) in framebuffer pixels, with `buttons` held (bit 0 left,
    /// 1 middle, 2 right).
    pub fn pointer(&self, x: u32, y: u32, buttons: u8) -> io::Result<()> {
        *self.buttons.lock() = buttons;
        self.pointer_raw(buttons & 0x7, x.min(u16::MAX as u32) as u16, y.min(u16::MAX as u32) as u16)
    }

    /// Wheel notches at (x, y): negative `dy` is up.
    pub fn scroll(&self, x: u32, y: u32, dx: i32, dy: i32) -> io::Result<()> {
        let held = *self.buttons.lock() & 0x7;
        let (x, y) = (x.min(u16::MAX as u32) as u16, y.min(u16::MAX as u32) as u16);
        let click = |button: u8, n: i32| -> io::Result<()> {
            for _ in 0..n.unsigned_abs().min(10) {
                self.pointer_raw(held | button, x, y)?;
                self.pointer_raw(held, x, y)?;
            }
            Ok(())
        };
        click(if dy < 0 { 1 << 3 } else { 1 << 4 }, dy)?;
        click(if dx < 0 { 1 << 5 } else { 1 << 6 }, dx)
    }

    /// Asks QEMU to resize the guest's display (the guest's driver must follow it).
    pub fn resize(&self, width: u32, height: u32) -> io::Result<()> {
        if !self.display.resizable.load(Ordering::Relaxed) || width == 0 || height == 0 {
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
        let _ = self.stream.lock().shutdown(std::net::Shutdown::Both);
    }
}

/// Makes the framebuffer `width`×`height`; returns whether its size changed (a new, blank
/// framebuffer, which needs a full update to fill).
fn resize_fb(display: &Display, width: u32, height: u32) -> bool {
    let mut fb = display.framebuffer.lock();
    if (fb.width, fb.height) == (width, height) {
        return false;
    }
    fb.width = width;
    fb.height = height;
    fb.pixels = vec![0; (width as usize) * (height as usize) * 4];
    true
}

fn read_loop(r: &mut impl Read, client: &RfbClient) -> io::Result<()> {
    let display = &client.display;
    let mut row = Vec::new();
    loop {
        match read_u8(r)? {
            0 => {
                skip(r, 1)?;
                let rects = read_u16(r)?;
                let mut resized = false;
                for _ in 0..rects {
                    let x = read_u16(r)? as usize;
                    let y = read_u16(r)? as usize;
                    let w = read_u16(r)? as usize;
                    let h = read_u16(r)? as usize;
                    let encoding = read_u32(r)? as i32;
                    match encoding {
                        ENC_RAW => {
                            row.resize(w * 4, 0);
                            for line in 0..h {
                                r.read_exact(&mut row)?;
                                for px in row.as_chunks_mut::<4>().0 {
                                    px[3] = 255;
                                }
                                let mut fb = display.framebuffer.lock();
                                let stride = fb.width as usize * 4;
                                if x + w <= fb.width as usize && y + line < fb.height as usize {
                                    let at = (y + line) * stride + x * 4;
                                    fb.pixels[at..at + w * 4].copy_from_slice(&row);
                                }
                            }
                        }
                        ENC_COPYRECT => {
                            let sx = read_u16(r)? as usize;
                            let sy = read_u16(r)? as usize;
                            let mut fb = display.framebuffer.lock();
                            let (fw, fh) = (fb.width as usize, fb.height as usize);
                            if sx + w <= fw && sy + h <= fh && x + w <= fw && y + h <= fh {
                                let stride = fw * 4;
                                let lines: Box<dyn Iterator<Item = usize>> = if sy < y { Box::new((0..h).rev()) } else { Box::new(0..h) };
                                for line in lines {
                                    let src = (sy + line) * stride + sx * 4;
                                    let dst = (y + line) * stride + x * 4;
                                    fb.pixels.copy_within(src..src + w * 4, dst);
                                }
                            }
                        }
                        ENC_DESKTOP_SIZE => resized |= resize_fb(display, w as u32, h as u32),
                        ENC_EXTENDED_DESKTOP_SIZE => {
                            display.resizable.store(true, Ordering::Relaxed);
                            let screens = read_u8(r)?;
                            skip(r, 3 + 16 * screens as u64)?;
                            // x is the reason, y the status. The size is the screen's
                            // current one, also when a request of ours was refused.
                            if w > 0 && h > 0 {
                                resized |= resize_fb(display, w as u32, h as u32);
                            }
                        }
                        ENC_QEMU_EXTENDED_KEY => display.extended_keys.store(true, Ordering::Relaxed),
                        other => return Err(bad(&format!("unexpected encoding {other}"))),
                    }
                }
                display.generation.fetch_add(1, Ordering::SeqCst);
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

/// The X keysym of a key named as the host UI names it, for servers without scan codes.
pub fn keysym_from_name(name: &str) -> u32 {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return c as u32;
    }
    match name {
        "enter" => 0xff0d,
        "backspace" => 0xff08,
        "tab" => 0xff09,
        "escape" => 0xff1b,
        "delete" => 0xffff,
        "home" => 0xff50,
        "left" => 0xff51,
        "up" => 0xff52,
        "right" => 0xff53,
        "down" => 0xff54,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "end" => 0xff57,
        "insert" => 0xff63,
        "space" => 0x20,
        "shift" => 0xffe1,
        "control" => 0xffe3,
        "alt" => 0xffe9,
        "platform" => 0xffeb,
        "capslock" => 0xffe5,
        f if f.starts_with('f') && f.len() <= 3 => f[1..].parse::<u32>().ok().filter(|n| (1..=12).contains(n)).map(|n| 0xffbd + n).unwrap_or(0),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::time::{Duration, Instant};

    #[test]
    fn keysyms() {
        assert_eq!(keysym_from_name("a"), 'a' as u32);
        assert_eq!(keysym_from_name("enter"), 0xff0d);
        assert_eq!(keysym_from_name("f1"), 0xffbe);
        assert_eq!(keysym_from_name("f12"), 0xffc9);
    }

    /// A fake server: handshake, one raw rectangle, one copy, then a resize.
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
            // Raw 2x1 at (0,0).
            for v in [0u16, 0, 2, 1] {
                up.extend_from_slice(&v.to_be_bytes());
            }
            up.extend_from_slice(&ENC_RAW.to_be_bytes());
            up.extend_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
            // Copy (0,0) 2x1 to (2,1).
            for v in [2u16, 1, 2, 1] {
                up.extend_from_slice(&v.to_be_bytes());
            }
            up.extend_from_slice(&ENC_COPYRECT.to_be_bytes());
            up.extend_from_slice(&0u16.to_be_bytes());
            up.extend_from_slice(&0u16.to_be_bytes());
            // Extended key support.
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
        let client = RfbClient::connect(&path).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while client.display.generation.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        {
            let fb = client.display.framebuffer.lock();
            assert_eq!((fb.width, fb.height), (4, 2));
            assert_eq!(&fb.pixels[..8], &[1, 2, 3, 255, 4, 5, 6, 255]);
            assert_eq!(&fb.pixels[24..32], &[1, 2, 3, 255, 4, 5, 6, 255]);
        }
        client.key(30, 'a' as u32, true).unwrap();
        server.join().unwrap();
        client.close();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
