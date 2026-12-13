//! The messages of the CUBE protocol.
//!
//! A message is its kind (u16), then its fields in order, little-endian; strings and byte
//! strings are a u32 length and the bytes. Kinds 0x01xx go both ways, 0x02xx from the host to
//! the guest, 0x03xx from the guest to the host. Unknown kinds decode to
//! [`DecodeError::UnknownKind`], which a reader skips, so a newer minor version can add
//! messages.

use crate::EncodeError;
pub use crate::wire::DecodeError;
use crate::wire::{Reader, Writer};

/// Which side sent a [`Message::Hello`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Host = 0,
    /// The guest's system service, which owns the device.
    GuestService = 1,
    /// A guest user session's helper, connected through the service.
    GuestSession = 2,
}

/// The family of the guest's operating system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum OsFamily {
    #[default]
    Unknown = 0,
    Linux = 1,
    Windows = 2,
}

/// What [`Message::Power`] asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PowerAction {
    Shutdown = 0,
    Reboot = 1,
    Suspend = 2,
    LockScreen = 3,
}

/// The pixel format of a display surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PixelFormat {
    /// 32 bits per pixel, bytes B, G, R, A (or X) in memory.
    Bgra8 = 0,
    /// 32 bits per pixel, bytes R, G, B, A in memory.
    Rgba8 = 1,
}

impl PixelFormat {
    /// Bytes per pixel.
    pub const fn bytes_per_pixel(self) -> u32 {
        4
    }
}

/// GPU APIs the guest can use, in [`Message::GpuInfo`].
pub mod gpu_api {
    pub const VULKAN: u32 = 1 << 0;
    pub const OPENGL: u32 = 1 << 1;
    pub const OPENCL: u32 = 1 << 2;
    pub const HIP: u32 = 1 << 3;
    pub const CUDA: u32 = 1 << 4;
    pub const DIRECT3D11: u32 = 1 << 5;
    pub const DIRECT3D12: u32 = 1 << 6;
    pub const VAAPI: u32 = 1 << 7;
}

/// Pointer buttons in [`Message::Pointer`].
pub mod buttons {
    pub const LEFT: u32 = 1 << 0;
    pub const MIDDLE: u32 = 1 << 1;
    pub const RIGHT: u32 = 1 << 2;
    pub const BACK: u32 = 1 << 3;
    pub const FORWARD: u32 = 1 << 4;
}

/// A CUBE message, borrowing its strings from the buffer it was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message<'a> {
    // Both ways.
    /// The first message of each side after the device is ready.
    Hello { version: u32, role: Role, features: u64, software: &'a str },
    /// Proof of life, once a second; `seq` increments.
    Heartbeat { seq: u64, uptime_ms: u64 },
    /// The clipboard of one side changed to this text.
    ClipboardText { text: &'a str },
    /// The clipboard of one side changed to this image (PNG).
    ClipboardPng { data: &'a [u8] },
    /// A surface slot written by the other side may be written again.
    SurfaceRelease { slot: u32 },
    /// Something went wrong handling a message.
    Error { code: u32, text: &'a str },

    // Host to guest.
    /// Set the guest's clock.
    SetTime { unix_nanos: i64 },
    /// Shut down, reboot, suspend or lock.
    Power { action: PowerAction },
    /// The host window's size: resize the guest's display to it.
    DisplayResize { width: u32, height: u32, scale_permille: u32 },
    /// Capture the screen into surface slots, at most `max_fps` frames a second.
    CaptureStart { max_fps: u32 },
    /// Stop capturing.
    CaptureStop,
    /// A key went down or up; `code` is a Linux evdev key code ([`crate::keymap`]).
    Key { code: u16, pressed: bool },
    /// The pointer's absolute position (0..=65535 across the screen) and buttons held.
    Pointer { x: u16, y: u16, buttons: u32 },
    /// The wheel turned, in 1/120 notches (positive is down and right).
    Scroll { dx: i32, dy: i32 },
    /// A host camera stream starts: frames come as [`Message::CameraFrame`].
    CameraStart { width: u32, height: u32, fourcc: u32, fps: u32 },
    /// A camera frame is in `slot`.
    CameraFrame { slot: u32, len: u32, seq: u64 },
    /// The camera stream stopped.
    CameraStop,
    /// Use `queues` queue pairs on the virtio-net interface with this MAC address.
    NetTune { mac: [u8; 6], queues: u32 },
    /// Ask for a fresh [`Message::GuestInfo`] and [`Message::GpuInfo`].
    QueryInfo,

    // Guest to host.
    /// About the guest.
    GuestInfo { os: OsFamily, os_name: &'a str, kernel: &'a str, hostname: &'a str, addresses: &'a str },
    /// The GPU APIs the guest can use ([`gpu_api`]) and its renderer.
    GpuInfo { apis: u32, renderer: &'a str, driver: &'a str },
    /// A captured frame is in `slot`; `damage` is the changed rectangle (x, y, w, h).
    FrameReady { slot: u32, width: u32, height: u32, stride: u32, format: PixelFormat, seq: u64, damage: [u32; 4] },
    /// The guest's cursor shape changed: `data` is BGRA, `width * height * 4` bytes.
    Cursor { width: u32, height: u32, hot_x: u32, hot_y: u32, data: &'a [u8] },
    /// The guest's session state: whether a user is logged in and the screen is locked.
    Session { logged_in: bool, locked: bool },
    /// A line of the agent's log.
    Log { level: u8, text: &'a str },
}

mod kind {
    pub const HELLO: u16 = 0x0101;
    pub const HEARTBEAT: u16 = 0x0102;
    pub const CLIPBOARD_TEXT: u16 = 0x0103;
    pub const CLIPBOARD_PNG: u16 = 0x0104;
    pub const SURFACE_RELEASE: u16 = 0x0105;
    pub const ERROR: u16 = 0x0106;

    pub const SET_TIME: u16 = 0x0201;
    pub const POWER: u16 = 0x0202;
    pub const DISPLAY_RESIZE: u16 = 0x0203;
    pub const CAPTURE_START: u16 = 0x0204;
    pub const CAPTURE_STOP: u16 = 0x0205;
    pub const KEY: u16 = 0x0206;
    pub const POINTER: u16 = 0x0207;
    pub const SCROLL: u16 = 0x0208;
    pub const CAMERA_START: u16 = 0x0209;
    pub const CAMERA_FRAME: u16 = 0x020A;
    pub const CAMERA_STOP: u16 = 0x020B;
    pub const NET_TUNE: u16 = 0x020C;
    pub const QUERY_INFO: u16 = 0x020D;

    pub const GUEST_INFO: u16 = 0x0301;
    pub const GPU_INFO: u16 = 0x0302;
    pub const FRAME_READY: u16 = 0x0303;
    pub const CURSOR: u16 = 0x0304;
    pub const SESSION: u16 = 0x0305;
    pub const LOG: u16 = 0x0306;
}

impl<'a> Message<'a> {
    fn write(&self, w: &mut Writer<'_>) {
        use Message::*;
        match *self {
            Hello { version, role, features, software } => {
                w.u16(kind::HELLO);
                w.u32(version);
                w.u8(role as u8);
                w.u64(features);
                w.str(software);
            }
            Heartbeat { seq, uptime_ms } => {
                w.u16(kind::HEARTBEAT);
                w.u64(seq);
                w.u64(uptime_ms);
            }
            ClipboardText { text } => {
                w.u16(kind::CLIPBOARD_TEXT);
                w.str(text);
            }
            ClipboardPng { data } => {
                w.u16(kind::CLIPBOARD_PNG);
                w.blob(data);
            }
            SurfaceRelease { slot } => {
                w.u16(kind::SURFACE_RELEASE);
                w.u32(slot);
            }
            Error { code, text } => {
                w.u16(kind::ERROR);
                w.u32(code);
                w.str(text);
            }
            SetTime { unix_nanos } => {
                w.u16(kind::SET_TIME);
                w.i64(unix_nanos);
            }
            Power { action } => {
                w.u16(kind::POWER);
                w.u8(action as u8);
            }
            DisplayResize { width, height, scale_permille } => {
                w.u16(kind::DISPLAY_RESIZE);
                w.u32(width);
                w.u32(height);
                w.u32(scale_permille);
            }
            CaptureStart { max_fps } => {
                w.u16(kind::CAPTURE_START);
                w.u32(max_fps);
            }
            CaptureStop => w.u16(kind::CAPTURE_STOP),
            Key { code, pressed } => {
                w.u16(kind::KEY);
                w.u16(code);
                w.bool(pressed);
            }
            Pointer { x, y, buttons } => {
                w.u16(kind::POINTER);
                w.u16(x);
                w.u16(y);
                w.u32(buttons);
            }
            Scroll { dx, dy } => {
                w.u16(kind::SCROLL);
                w.i32(dx);
                w.i32(dy);
            }
            CameraStart { width, height, fourcc, fps } => {
                w.u16(kind::CAMERA_START);
                w.u32(width);
                w.u32(height);
                w.u32(fourcc);
                w.u32(fps);
            }
            CameraFrame { slot, len, seq } => {
                w.u16(kind::CAMERA_FRAME);
                w.u32(slot);
                w.u32(len);
                w.u64(seq);
            }
            CameraStop => w.u16(kind::CAMERA_STOP),
            NetTune { mac, queues } => {
                w.u16(kind::NET_TUNE);
                w.bytes(&mac);
                w.u32(queues);
            }
            QueryInfo => w.u16(kind::QUERY_INFO),
            GuestInfo { os, os_name, kernel, hostname, addresses } => {
                w.u16(kind::GUEST_INFO);
                w.u8(os as u8);
                w.str(os_name);
                w.str(kernel);
                w.str(hostname);
                w.str(addresses);
            }
            GpuInfo { apis, renderer, driver } => {
                w.u16(kind::GPU_INFO);
                w.u32(apis);
                w.str(renderer);
                w.str(driver);
            }
            FrameReady { slot, width, height, stride, format, seq, damage } => {
                w.u16(kind::FRAME_READY);
                w.u32(slot);
                w.u32(width);
                w.u32(height);
                w.u32(stride);
                w.u8(format as u8);
                w.u64(seq);
                for v in damage {
                    w.u32(v);
                }
            }
            Cursor { width, height, hot_x, hot_y, data } => {
                w.u16(kind::CURSOR);
                w.u32(width);
                w.u32(height);
                w.u32(hot_x);
                w.u32(hot_y);
                w.blob(data);
            }
            Session { logged_in, locked } => {
                w.u16(kind::SESSION);
                w.bool(logged_in);
                w.bool(locked);
            }
            Log { level, text } => {
                w.u16(kind::LOG);
                w.u8(level);
                w.str(text);
            }
        }
    }

    /// The bytes [`Message::encode`] writes.
    pub fn encoded_len(&self) -> usize {
        let mut w = Writer::counting();
        self.write(&mut w);
        w.len()
    }

    /// Encodes into `buf` and returns the bytes written.
    pub fn encode(&self, buf: &mut [u8]) -> Result<usize, EncodeError> {
        let needed = self.encoded_len();
        if buf.len() < needed {
            return Err(EncodeError { needed });
        }
        let mut w = Writer::new(buf);
        self.write(&mut w);
        Ok(w.len())
    }

    /// Encodes into a new vector.
    #[cfg(feature = "alloc")]
    pub fn to_vec(&self) -> alloc::vec::Vec<u8> {
        let mut buf = alloc::vec![0u8; self.encoded_len()];
        let mut w = Writer::new(&mut buf);
        self.write(&mut w);
        buf
    }

    /// Decodes one message; trailing bytes (fields of a newer minor version) are ignored.
    pub fn decode(buf: &'a [u8]) -> Result<Self, DecodeError> {
        use Message::*;
        let mut r = Reader::new(buf);
        let k = r.u16()?;
        Ok(match k {
            kind::HELLO => Hello {
                version: r.u32()?,
                role: match r.u8()? {
                    0 => Role::Host,
                    1 => Role::GuestService,
                    2 => Role::GuestSession,
                    _ => return Err(DecodeError::BadValue),
                },
                features: r.u64()?,
                software: r.str()?,
            },
            kind::HEARTBEAT => Heartbeat { seq: r.u64()?, uptime_ms: r.u64()? },
            kind::CLIPBOARD_TEXT => ClipboardText { text: r.str()? },
            kind::CLIPBOARD_PNG => ClipboardPng { data: r.blob()? },
            kind::SURFACE_RELEASE => SurfaceRelease { slot: r.u32()? },
            kind::ERROR => Error { code: r.u32()?, text: r.str()? },
            kind::SET_TIME => SetTime { unix_nanos: r.i64()? },
            kind::POWER => Power {
                action: match r.u8()? {
                    0 => PowerAction::Shutdown,
                    1 => PowerAction::Reboot,
                    2 => PowerAction::Suspend,
                    3 => PowerAction::LockScreen,
                    _ => return Err(DecodeError::BadValue),
                },
            },
            kind::DISPLAY_RESIZE => DisplayResize { width: r.u32()?, height: r.u32()?, scale_permille: r.u32()? },
            kind::CAPTURE_START => CaptureStart { max_fps: r.u32()? },
            kind::CAPTURE_STOP => CaptureStop,
            kind::KEY => Key { code: r.u16()?, pressed: r.bool()? },
            kind::POINTER => Pointer { x: r.u16()?, y: r.u16()?, buttons: r.u32()? },
            kind::SCROLL => Scroll { dx: r.i32()?, dy: r.i32()? },
            kind::CAMERA_START => CameraStart { width: r.u32()?, height: r.u32()?, fourcc: r.u32()?, fps: r.u32()? },
            kind::CAMERA_FRAME => CameraFrame { slot: r.u32()?, len: r.u32()?, seq: r.u64()? },
            kind::CAMERA_STOP => CameraStop,
            kind::NET_TUNE => NetTune { mac: r.bytes(6)?.try_into().unwrap(), queues: r.u32()? },
            kind::QUERY_INFO => QueryInfo,
            kind::GUEST_INFO => GuestInfo {
                os: match r.u8()? {
                    1 => OsFamily::Linux,
                    2 => OsFamily::Windows,
                    _ => OsFamily::Unknown,
                },
                os_name: r.str()?,
                kernel: r.str()?,
                hostname: r.str()?,
                addresses: r.str()?,
            },
            kind::GPU_INFO => GpuInfo { apis: r.u32()?, renderer: r.str()?, driver: r.str()? },
            kind::FRAME_READY => FrameReady {
                slot: r.u32()?,
                width: r.u32()?,
                height: r.u32()?,
                stride: r.u32()?,
                format: match r.u8()? {
                    0 => PixelFormat::Bgra8,
                    1 => PixelFormat::Rgba8,
                    _ => return Err(DecodeError::BadValue),
                },
                seq: r.u64()?,
                damage: [r.u32()?, r.u32()?, r.u32()?, r.u32()?],
            },
            kind::CURSOR => Cursor { width: r.u32()?, height: r.u32()?, hot_x: r.u32()?, hot_y: r.u32()?, data: r.blob()? },
            kind::SESSION => Session { logged_in: r.bool()?, locked: r.bool()? },
            kind::LOG => Log { level: r.u8()?, text: r.str()? },
            other => return Err(DecodeError::UnknownKind(other)),
        })
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    fn all() -> std::vec::Vec<Message<'static>> {
        use Message::*;
        std::vec![
            Hello { version: crate::PROTOCOL_VERSION, role: Role::GuestService, features: crate::features::ALL, software: "cube-agent 0.1.0" },
            Heartbeat { seq: 42, uptime_ms: 1_000_000 },
            ClipboardText { text: "こんにちは, clipboard" },
            ClipboardPng { data: &[0x89, b'P', b'N', b'G'] },
            SurfaceRelease { slot: 2 },
            Error { code: 7, text: "nope" },
            SetTime { unix_nanos: -5 },
            Power { action: PowerAction::Reboot },
            DisplayResize { width: 2560, height: 1440, scale_permille: 1250 },
            CaptureStart { max_fps: 144 },
            CaptureStop,
            Key { code: 30, pressed: true },
            Pointer { x: 65535, y: 0, buttons: buttons::LEFT | buttons::RIGHT },
            Scroll { dx: -120, dy: 240 },
            CameraStart { width: 1280, height: 720, fourcc: u32::from_le_bytes(*b"YUYV"), fps: 30 },
            CameraFrame { slot: 1, len: 1280 * 720 * 2, seq: 9 },
            CameraStop,
            NetTune { mac: [0x52, 0x54, 0, 1, 2, 3], queues: 8 },
            QueryInfo,
            GuestInfo { os: OsFamily::Windows, os_name: "Windows 11", kernel: "10.0.26100", hostname: "cube", addresses: "10.0.2.15" },
            GpuInfo { apis: gpu_api::VULKAN | gpu_api::OPENCL, renderer: "Virtio-GPU Venus", driver: "Mesa 26" },
            FrameReady { slot: 0, width: 1920, height: 1080, stride: 7680, format: PixelFormat::Bgra8, seq: 1, damage: [0, 0, 1920, 1080] },
            Cursor { width: 1, height: 1, hot_x: 0, hot_y: 0, data: &[1, 2, 3, 4] },
            Session { logged_in: true, locked: false },
            Log { level: 3, text: "hello" },
        ]
    }

    #[test]
    fn round_trip() {
        for msg in all() {
            let bytes = msg.to_vec();
            assert_eq!(bytes.len(), msg.encoded_len());
            assert_eq!(Message::decode(&bytes), Ok(msg), "{msg:?}");
            // Every strict prefix is truncated.
            for cut in 0..bytes.len() {
                assert_eq!(Message::decode(&bytes[..cut]), Err(DecodeError::Truncated), "{msg:?} cut at {cut}");
            }
            // Trailing bytes are ignored.
            let mut longer = bytes.clone();
            longer.extend_from_slice(&[0xAA; 5]);
            assert_eq!(Message::decode(&longer), Ok(msg));
        }
    }

    #[test]
    fn encode_into_small_buffer() {
        let msg = Message::ClipboardText { text: "abc" };
        let mut small = [0u8; 4];
        assert_eq!(msg.encode(&mut small), Err(EncodeError { needed: 9 }));
    }

    #[test]
    fn unknown_and_bad() {
        assert_eq!(Message::decode(&[0xFF, 0x7F]), Err(DecodeError::UnknownKind(0x7FFF)));
        assert_eq!(Message::decode(&[0x02, 0x02, 9]), Err(DecodeError::BadValue));
        assert_eq!(Message::decode(&[0x03, 0x01, 3, 0, 0, 0, 0xFF, 0xFE, 0xFD]), Err(DecodeError::BadUtf8));
    }
}
