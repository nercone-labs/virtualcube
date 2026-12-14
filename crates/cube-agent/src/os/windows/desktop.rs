//! The session helper's side on Windows: the clipboard, display modes, locking, input.

use super::capture::Capture;
use crate::session::Sender;
use cube_protocol::Message;
use cube_protocol::keymap;
use cube_protocol::message::buttons;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::Graphics::Gdi::{
    CDS_TYPE, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
    EnumDisplaySettingsW,
};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, OpenInputDesktop, SetThreadDesktop};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSE_EVENT_FLAGS,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, SendInput, VIRTUAL_KEY,
};

/// evdev KEY_ZENKAKUHANKAKU.
const ZENKAKU_HANKAKU: u16 = 85;
const XBUTTON1: u32 = 1;
const XBUTTON2: u32 = 2;
const GENERIC_ALL: u32 = 0x1000_0000;

pub struct Desktop {
    clipboard_seq: u32,
    clipboard: Option<String>,
    buttons: u32,
    /// Keys the host holds down (evdev codes), let go of when the helper stops.
    keys: Vec<u16>,
    /// The last pointer position, for button releases sent without a move.
    pointer: (i32, i32),
    capture: Option<Capture>,
}

/// A wheel turn larger than this (in 1/120 notches) is cut to it: a hundred notches at once.
const MAX_WHEEL: i32 = 120 * 100;

/// Moves this thread to the desktop that has the input now (the user's, or the secure one
/// of UAC and the lock screen), so input and capture reach what is on the screen.
pub(super) fn follow_input_desktop() {
    // SAFETY: the desktop handle is closed after the thread switched to it (the thread keeps
    // its own reference).
    unsafe {
        if let Ok(desk) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_ACCESS_FLAGS(GENERIC_ALL)) {
            let _ = SetThreadDesktop(desk);
            let _ = CloseDesktop(desk);
        }
    }
}

impl Desktop {
    pub fn new() -> Self {
        Self { clipboard_seq: 0, clipboard: None, buttons: 0, keys: Vec::new(), pointer: (0, 0), capture: None }
    }

    pub fn clipboard_get(&mut self) -> Option<String> {
        // SAFETY: clipboard calls, with the clipboard opened and closed around them; the
        // global memory is locked only while it is read.
        unsafe {
            let seq = GetClipboardSequenceNumber();
            if seq == self.clipboard_seq {
                return self.clipboard.clone();
            }
            OpenClipboard(None).ok()?;
            let text = (|| {
                let h = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
                let mem = HGLOBAL(h.0);
                let ptr = GlobalLock(mem) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let max = GlobalSize(mem) / 2;
                let len = (0..max).take_while(|&i| *ptr.add(i) != 0).count();
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                let _ = GlobalUnlock(mem);
                Some(text)
            })();
            let _ = CloseClipboard();
            self.clipboard_seq = seq;
            self.clipboard = text;
            self.clipboard.clone()
        }
    }

    pub fn clipboard_set(&mut self, text: &str) {
        let wide = super::wide(text);
        // SAFETY: the memory is handed to the clipboard, which owns it after SetClipboardData.
        unsafe {
            if OpenClipboard(None).is_err() {
                return;
            }
            let _ = EmptyClipboard();
            if let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
                let ptr = GlobalLock(mem) as *mut u16;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                    let _ = GlobalUnlock(mem);
                    let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(mem.0)));
                }
            }
            let _ = CloseClipboard();
            self.clipboard_seq = GetClipboardSequenceNumber();
            self.clipboard = Some(text.to_owned());
        }
    }

    /// Switches to the display mode closest to `width` x `height` (the driver offers a fixed
    /// list; virtio-gpu and most GPUs include the common window sizes).
    pub fn resize(&mut self, width: u32, height: u32) {
        // SAFETY: DEVMODEW structures with their size set.
        unsafe {
            let mut best: Option<(u64, DEVMODEW)> = None;
            // Drivers list a few hundred modes at most; the bound only guards against one that
            // never ends its list.
            for i in 0..10_000 {
                let mut mode = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
                if !EnumDisplaySettingsW(None, ENUM_DISPLAY_SETTINGS_MODE(i), &mut mode).as_bool() {
                    break;
                }
                if mode.dmPelsWidth > width || mode.dmPelsHeight > height {
                    continue;
                }
                let waste = (width - mode.dmPelsWidth) as u64 * height as u64 + (height - mode.dmPelsHeight) as u64 * width as u64;
                if best.as_ref().is_none_or(|(w, _)| waste < *w) {
                    best = Some((waste, mode));
                }
            }
            let mut current = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
            let have = EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut current).as_bool();
            if let Some((_, mut mode)) = best {
                if have && current.dmPelsWidth == mode.dmPelsWidth && current.dmPelsHeight == mode.dmPelsHeight {
                    return;
                }
                mode.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
                let r = ChangeDisplaySettingsExW(None, Some(&mode), None, CDS_TYPE(0), None);
                if r != DISP_CHANGE_SUCCESSFUL {
                    log::warn!("display mode {}x{}: {r:?}", mode.dmPelsWidth, mode.dmPelsHeight);
                }
            }
        }
    }

    pub fn lock(&mut self) {
        // SAFETY: plain call.
        unsafe {
            let _ = LockWorkStation();
        }
    }

    fn send_inputs(inputs: &[INPUT]) {
        if inputs.is_empty() {
            return;
        }
        follow_input_desktop();
        // SAFETY: a slice of initialized INPUT structures.
        let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
        if (sent as usize) < inputs.len() {
            log::debug!("SendInput took {sent} of {} events (the input desktop may be blocked)", inputs.len());
        }
    }

    fn mouse(dx: i32, dy: i32, data: u32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
    }

    /// The keyboard event for an evdev key, by scan code, or by virtual key for the keys
    /// whose scan code Windows reads differently ([`keymap::windows_virtual_key`]).
    fn key_input(code: u16, pressed: bool) -> Option<INPUT> {
        let up = if pressed { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
        let (vk, scan, flags) = if let Some(vk) = keymap::windows_virtual_key(code) {
            (vk, 0, up)
        } else if code == ZENKAKU_HANKAKU {
            // keycodemapdb's 0x76 is F24 to Windows; Japanese keyboards send this key as 0x29.
            (0, 0x29, KEYEVENTF_SCANCODE | up)
        } else {
            let (scan, extended) = keymap::scancode_from_evdev(code)?;
            let mut flags = KEYEVENTF_SCANCODE | up;
            if extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            (0, scan as u16, flags)
        };
        Some(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        })
    }

    /// Injects keyboard and pointer input from the host.
    pub fn input(&mut self, msg: &Message<'_>) {
        match *msg {
            Message::Key { code, pressed } => {
                let Some(input) = Self::key_input(code, pressed) else { return };
                if pressed {
                    if !self.keys.contains(&code) && self.keys.len() < 256 {
                        self.keys.push(code);
                    }
                } else {
                    self.keys.retain(|&k| k != code);
                }
                Self::send_inputs(&[input]);
            }
            Message::Pointer { x, y, buttons: now } => {
                // 0..=65535 across the primary display, which is the one captured (output 0).
                let (x, y) = (x as i32, y as i32);
                self.pointer = (x, y);
                let mut inputs = vec![Self::mouse(x, y, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE)];
                self.buttons_to(now, &mut inputs);
                Self::send_inputs(&inputs);
            }
            Message::Scroll { dx, dy } => {
                let mut inputs = Vec::new();
                if dy != 0 {
                    // Windows counts forward (up) as positive.
                    let notches = dy.clamp(-MAX_WHEEL, MAX_WHEEL).wrapping_neg();
                    inputs.push(Self::mouse(0, 0, notches as u32, MOUSEEVENTF_WHEEL));
                }
                if dx != 0 {
                    inputs.push(Self::mouse(0, 0, dx.clamp(-MAX_WHEEL, MAX_WHEEL) as u32, MOUSEEVENTF_HWHEEL));
                }
                Self::send_inputs(&inputs);
            }
            _ => {}
        }
    }

    /// Adds the button presses and releases that take the held buttons to `now`.
    fn buttons_to(&mut self, now: u32, inputs: &mut Vec<INPUT>) {
        let (x, y) = self.pointer;
        let changed = now ^ self.buttons;
        let pairs = [
            (buttons::LEFT, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
            (buttons::RIGHT, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
            (buttons::MIDDLE, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
            (buttons::BACK, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1),
            (buttons::FORWARD, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2),
        ];
        for (bit, down, up, data) in pairs {
            if changed & bit != 0 {
                let flags = if now & bit != 0 { down } else { up };
                inputs.push(Self::mouse(x, y, data, flags | MOUSEEVENTF_ABSOLUTE));
            }
        }
        self.buttons = now;
    }

    /// Lets go of every key and button the host holds, so none stays down when the host goes
    /// away in the middle of a press.
    pub fn release_input(&mut self) {
        let mut inputs: Vec<INPUT> = self.keys.drain(..).rev().filter_map(|k| Self::key_input(k, false)).collect();
        self.buttons_to(0, &mut inputs);
        Self::send_inputs(&inputs);
    }

    pub fn start_capture(&mut self, max_fps: u32, send: Sender) {
        self.stop_capture();
        match Capture::start(max_fps, send) {
            Ok(c) => self.capture = Some(c),
            Err(e) => log::warn!("screen capture: {e}"),
        }
    }

    pub fn stop_capture(&mut self) {
        self.capture = None;
    }

    pub fn release(&mut self, slot: u32) {
        if let Some(c) = &self.capture {
            c.release(slot);
        }
    }
}
