//! The session helper: runs in the user's desktop and does what the service cannot from
//! outside it: the clipboard, the display's size, locking, and (Windows) screen capture and
//! input.

use crate::ipc;
use crate::os::Desktop;
use cube_protocol::Message;
use cube_protocol::message::PowerAction;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Locks a mutex, also after a thread panicked while holding it: the data here (a writer, the
/// desktop's state) stays usable.
pub fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sends messages to the service from any thread.
#[derive(Clone)]
pub struct Sender(Arc<Mutex<Box<dyn Write + Send>>>);

impl Sender {
    pub fn send(&self, msg: &Message<'_>) -> bool {
        ipc::write_message(&mut *lock(&self.0), msg).is_ok()
    }
}

/// Runs until the service goes away.
pub fn run(mut reader: Box<dyn Read + Send>, writer: Box<dyn Write + Send>) {
    let sender = Sender(Arc::new(Mutex::new(writer)));
    let desktop = Arc::new(Mutex::new(Desktop::new()));
    // The text last exchanged, so a change made by the host is not sent back.
    let initial = lock(&desktop).clipboard_get().unwrap_or_default();
    let last_clip = Arc::new(Mutex::new(initial));
    let done = Arc::new(AtomicBool::new(false));

    // Watch the clipboard.
    let watcher = {
        let (desktop, last_clip, sender, done) = (desktop.clone(), last_clip.clone(), sender.clone(), done.clone());
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(500));
                let Some(text) = lock(&desktop).clipboard_get() else { continue };
                let mut last = lock(&last_clip);
                if text.is_empty() || *last == text {
                    continue;
                }
                *last = text.clone();
                drop(last);
                let clipped = ipc::clip_text(&text, ipc::MAX_CLIPBOARD_TEXT);
                if clipped.len() < text.len() {
                    log::info!("clipboard text of {} bytes cut to {} for the host", text.len(), clipped.len());
                }
                if !sender.send(&Message::ClipboardText { text: clipped }) {
                    return;
                }
            }
        })
    };

    loop {
        let frame = match ipc::read_frame(&mut reader) {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                log::warn!("service connection: {e}");
                break;
            }
        };
        let Ok(msg) = Message::decode(&frame) else { continue };
        let mut d = lock(&desktop);
        match msg {
            Message::ClipboardText { text } => {
                *lock(&last_clip) = text.to_owned();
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
    // Let go of keys and buttons the host held, and stop capturing.
    done.store(true, Ordering::SeqCst);
    let mut d = lock(&desktop);
    d.release_input();
    d.stop_capture();
    drop(d);
    let _ = watcher.join();
}
