//! The session helper: runs in the user's desktop and does what the service cannot from
//! outside it: the clipboard, the display's size, locking, and (Windows) screen capture and
//! input.

use crate::ipc;
use crate::os::Desktop;
use cube_protocol::Message;
use cube_protocol::message::PowerAction;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Sends messages to the service from any thread.
#[derive(Clone)]
pub struct Sender(Arc<Mutex<Box<dyn Write + Send>>>);

impl Sender {
    pub fn send(&self, msg: &Message<'_>) -> bool {
        ipc::write_message(&mut *self.0.lock().unwrap(), msg).is_ok()
    }
}

/// Runs until the service goes away.
pub fn run(mut reader: Box<dyn Read + Send>, writer: Box<dyn Write + Send>) {
    let sender = Sender(Arc::new(Mutex::new(writer)));
    let desktop = Arc::new(Mutex::new(Desktop::new()));
    // The text last exchanged, so a change made by the host is not sent back.
    let last_clip = Arc::new(Mutex::new(desktop.lock().unwrap().clipboard_get().unwrap_or_default()));

    // Watch the clipboard.
    {
        let (desktop, last_clip, sender) = (desktop.clone(), last_clip.clone(), sender.clone());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let Some(text) = desktop.lock().unwrap().clipboard_get() else { continue };
                let mut last = last_clip.lock().unwrap();
                if !text.is_empty() && *last != text {
                    *last = text.clone();
                    drop(last);
                    if !sender.send(&Message::ClipboardText { text: &text }) {
                        return;
                    }
                }
            }
        });
    }

    loop {
        let frame = match ipc::read_frame(&mut reader) {
            Ok(Some(f)) => f,
            Ok(None) => return,
            Err(e) => {
                log::warn!("service connection: {e}");
                return;
            }
        };
        let Ok(msg) = Message::decode(&frame) else { continue };
        let mut d = desktop.lock().unwrap();
        match msg {
            Message::ClipboardText { text } => {
                *last_clip.lock().unwrap() = text.to_owned();
                d.clipboard_set(text);
            }
            Message::DisplayResize { width, height, .. } => d.resize(width, height),
            Message::Power { action: PowerAction::LockScreen } => d.lock(),
            Message::CaptureStart { max_fps } => d.start_capture(max_fps, sender.clone()),
            Message::CaptureStop => d.stop_capture(),
            Message::SurfaceRelease { slot } => d.release(slot),
            Message::Key { .. } | Message::Pointer { .. } | Message::Scroll { .. } => d.input(&msg),
            _ => {}
        }
    }
}
