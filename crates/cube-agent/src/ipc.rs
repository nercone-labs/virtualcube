//! Messages between the agent's service, which owns the device, and its session helper in
//! the user's desktop: CUBE messages framed by a little-endian u32 length.

use cube_protocol::Message;
use std::io::{self, Read, Write};

/// The largest frame accepted.
const MAX_FRAME: u32 = cube_protocol::ring::MAX_RECORD;

pub fn write_message(w: &mut impl Write, msg: &Message<'_>) -> io::Result<()> {
    let body = msg.to_vec();
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    w.write_all(&frame)?;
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
    }
}
