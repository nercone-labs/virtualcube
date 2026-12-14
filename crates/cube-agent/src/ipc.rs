//! Messages between the agent's service, which owns the device, and its session helper in
//! the user's desktop: CUBE messages framed by a little-endian u32 length.

use cube_protocol::Message;
use std::io::{self, Read, Write};

/// The largest frame accepted.
const MAX_FRAME: u32 = cube_protocol::ring::MAX_RECORD;

/// A message as one frame: its length, then its bytes.
pub fn frame(msg: &Message<'_>) -> io::Result<Vec<u8>> {
    let len = msg.encoded_len();
    if len > MAX_FRAME as usize {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("a {len}-byte message is too large")));
    }
    let mut frame = vec![0u8; 4 + len];
    frame[..4].copy_from_slice(&(len as u32).to_le_bytes());
    // The buffer is exactly as long as the message needs.
    let _ = msg.encode(&mut frame[4..]);
    Ok(frame)
}

pub fn write_message(w: &mut impl Write, msg: &Message<'_>) -> io::Result<()> {
    w.write_all(&frame(msg)?)?;
    w.flush()
}

/// Reads one frame's bytes; `None` at the end of the stream.
pub fn read_frame(r: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(len);
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    Ok(Some(body))
}

/// Whether a message from the host is for the session helper rather than the service.
pub fn for_session(msg: &Message<'_>) -> bool {
    matches!(
        msg,
        Message::ClipboardText { .. }
            | Message::ClipboardPng { .. }
            | Message::DisplayResize { .. }
            | Message::CaptureStart { .. }
            | Message::CaptureStop
            | Message::Key { .. }
            | Message::Pointer { .. }
            | Message::Scroll { .. }
            | Message::SurfaceRelease { .. }
            | Message::Power { action: cube_protocol::message::PowerAction::LockScreen }
    )
}

/// Whether the service passes a message from a session helper on to the host. Helpers are
/// less trusted than the service (on Linux any local user can run one), so they may only
/// send what a helper has to say.
pub fn from_session(msg: &Message<'_>) -> bool {
    matches!(
        msg,
        Message::ClipboardText { .. }
            | Message::ClipboardPng { .. }
            | Message::FrameReady { .. }
            | Message::Cursor { .. }
            | Message::Session { .. }
            | Message::Error { .. }
    )
}

/// The longest clipboard text that fits one message: `max` bytes at most, cut at a character
/// boundary.
pub fn clip_text(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The most clipboard text sent in one message: what fits a ring record, with room for the
/// message's own fields.
pub const MAX_CLIPBOARD_TEXT: usize = MAX_FRAME as usize - 64;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let mut buf = Vec::new();
        write_message(&mut buf, &Message::ClipboardText { text: "x" }).unwrap();
        write_message(&mut buf, &Message::CaptureStop).unwrap();
        let mut r = &buf[..];
        assert_eq!(Message::decode(&read_frame(&mut r).unwrap().unwrap()).unwrap(), Message::ClipboardText { text: "x" });
        assert_eq!(Message::decode(&read_frame(&mut r).unwrap().unwrap()).unwrap(), Message::CaptureStop);
        assert!(read_frame(&mut r).unwrap().is_none());
        assert!(for_session(&Message::Key { code: 1, pressed: true }));
        assert!(!for_session(&Message::SetTime { unix_nanos: 0 }));
        assert!(from_session(&Message::ClipboardText { text: "x" }));
        assert!(!from_session(&Message::Hello { version: 0, role: cube_protocol::message::Role::GuestService, features: 0, software: "" }));
        let huge = "x".repeat(MAX_FRAME as usize + 1);
        assert!(write_message(&mut buf, &Message::ClipboardText { text: &huge }).is_err());
        let clipped = clip_text(&huge, MAX_CLIPBOARD_TEXT);
        assert!(write_message(&mut Vec::new(), &Message::ClipboardText { text: clipped }).is_ok());
        assert_eq!(clip_text("aあ", 2), "a");
        assert_eq!(clip_text("aあ", 4), "aあ");
    }
}
