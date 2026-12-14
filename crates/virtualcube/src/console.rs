//! The screen of a running machine, and the keyboard and pointer that go to it.

use crate::ui::theme;
use cube_protocol::Message;
use cube_protocol::keymap;
use gpui::{
    App, Bounds, Context, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, Pixels, Point, RenderImage, ScrollDelta, ScrollEvent, Task, Window, canvas, div, img, prelude::*,
};
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vcube_vmm::Machine;
use vcube_vmm::rfb::keysym_from_name;

pub struct ConsoleView {
    machine: Arc<Machine>,
    focus: FocusHandle,
    image: Option<Arc<RenderImage>>,
    /// The framebuffer's size when `image` was made.
    fb_size: (u32, u32),
    drawn_generation: u64,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    modifiers: Modifiers,
    /// Keys pressed in the guest and not yet released, with the modifiers they were pressed
    /// with: a platform can lose a key's release (X11 with an input method), so a key is also
    /// released when a modifier it was pressed with is, or when the console loses focus.
    held: Vec<(String, Modifiers)>,
    buttons: u8,
    last_resize: Option<(u32, u32, Instant)>,
    scale: f32,
    _poll: Task<()>,
}

type ModifierKey = (&'static str, fn(&Modifiers) -> bool);

const MOD_KEYS: [ModifierKey; 4] = [("shift", |m| m.shift), ("control", |m| m.control), ("alt", |m| m.alt), ("platform", |m| m.platform)];

impl ConsoleView {
    pub fn new(machine: Arc<Machine>, cx: &mut Context<Self>) -> Self {
        // Redraw when the guest's screen changes, at up to the display's refresh rate.
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(6)).await;
                let Ok(()) = this.update(cx, |view, cx| {
                    let generation = view.machine.display.lock().as_ref().map(|d| d.generation.load(Ordering::SeqCst)).unwrap_or(0);
                    if generation != view.drawn_generation {
                        cx.notify();
                    }
                }) else {
                    return;
                };
            }
        });
        Self {
            machine,
            focus: cx.focus_handle(),
            image: None,
            fb_size: (0, 0),
            drawn_generation: 0,
            bounds: Rc::new(Cell::new(Bounds::default())),
            modifiers: Modifiers::default(),
            held: Vec::new(),
            buttons: 0,
            last_resize: None,
            scale: 1.0,
            _poll: poll,
        }
    }

    /// Makes a new image from the framebuffer when it changed, dropping the old one from the
    /// GPU's atlas.
    fn refresh_image(&mut self, window: &mut Window, cx: &mut App) {
        let Some(display) = self.machine.display.lock().clone() else { return };
        let generation = display.generation.load(Ordering::SeqCst);
        if generation == self.drawn_generation && self.image.is_some() {
            return;
        }
        let fb = display.framebuffer.lock();
        if fb.width == 0 || fb.height == 0 {
            return;
        }
        let Some(buffer) = image::RgbaImage::from_raw(fb.width, fb.height, fb.pixels.clone()) else { return };
        self.fb_size = (fb.width, fb.height);
        drop(fb);
        let frame = image::Frame::new(buffer);
        let new = Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1)));
        if let Some(old) = self.image.replace(new) {
            cx.drop_image(old, Some(window));
        }
        self.drawn_generation = generation;
    }

    /// Where a window position falls on the guest's screen, in its pixels.
    fn to_guest(&self, pos: Point<Pixels>) -> Option<(u32, u32)> {
        let b = self.bounds.get();
        let (w, h) = self.fb_size;
        if w == 0 || h == 0 {
            return None;
        }
        let (bw, bh) = (b.size.width.as_f32(), b.size.height.as_f32());
        let scale = (bw / w as f32).min(bh / h as f32);
        let ox = b.origin.x.as_f32() + (bw - w as f32 * scale) / 2.0;
        let oy = b.origin.y.as_f32() + (bh - h as f32 * scale) / 2.0;
        let x = ((pos.x.as_f32() - ox) / scale).clamp(0.0, w as f32 - 1.0);
        let y = ((pos.y.as_f32() - oy) / scale).clamp(0.0, h as f32 - 1.0);
        Some((x as u32, y as u32))
    }

    fn send_pointer(&self, pos: Point<Pixels>) {
        let Some((x, y)) = self.to_guest(pos) else { return };
        if let Some(rfb) = self.machine.rfb.lock().as_ref() {
            let _ = rfb.pointer(x, y, self.buttons);
        } else {
            let (w, h) = self.fb_size;
            let ax = (x as u64 * 65535 / (w.max(2) as u64 - 1)) as u16;
            let ay = (y as u64 * 65535 / (h.max(2) as u64 - 1)) as u16;
            self.machine.agent_input(&Message::Pointer { x: ax, y: ay, buttons: self.buttons as u32 });
        }
    }

    /// Sends a key to the guest. `name` is gpui's key name, which may be the symbol Shift
    /// typed (`_`); the guest gets the key that types it, and the keysym of what it types:
    /// QEMU compares a letter's case with the Shift state and toggles Caps Lock when they differ.
    fn send_key(&self, name: &str, down: bool) {
        log::trace!("key {name:?} down={down}");
        let Some(code) = keymap::evdev_from_name(name) else { return };
        if let Some(rfb) = self.machine.rfb.lock().as_ref() {
            let keysym = match name.chars().next() {
                Some(c) if name.len() == 1 && c.is_ascii_alphabetic() => {
                    (if self.modifiers.shift { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }) as u32
                }
                _ => keysym_from_name(name),
            };
            let _ = rfb.key(code, keysym, down);
        } else {
            self.machine.agent_input(&Message::Key { code, pressed: down });
        }
    }

    /// Whether `name` is a symbol typed with Shift, or a capital.
    fn shifted(name: &str) -> bool {
        keymap::unshifted(name) != name || (name.len() == 1 && name.chars().all(|c| c.is_ascii_uppercase()))
    }

    fn button_bit(button: MouseButton) -> u8 {
        match button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 4,
            _ => 0,
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        // Key events carry the modifiers too: a platform may not report a modifier change
        // before the key it changes (X11 sends none to a window without keyboard focus). Some
        // name a shifted key by its symbol and leave Shift out of its modifiers.
        let mut modifiers = ev.keystroke.modifiers;
        modifiers.shift |= Self::shifted(key);
        self.sync_modifiers(modifiers);
        let base = keymap::unshifted(key).to_ascii_lowercase();
        if !self.held.iter().any(|(k, _)| *k == base) {
            self.held.push((base, modifiers));
        }
        self.send_key(key, true);
        cx.stop_propagation();
    }

    fn on_key_up(&mut self, ev: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let base = keymap::unshifted(key).to_ascii_lowercase();
        if let Some(i) = self.held.iter().position(|(k, _)| *k == base) {
            self.held.remove(i);
            self.send_key(key, false);
        }
        cx.stop_propagation();
    }

    fn on_modifiers(&mut self, ev: &ModifiersChangedEvent, _: &mut Window, _: &mut Context<Self>) {
        self.sync_modifiers(ev.modifiers);
    }

    /// Presses or releases the guest's modifier keys to match `modifiers`, first releasing
    /// the keys pressed with a modifier that is now up.
    fn sync_modifiers(&mut self, modifiers: Modifiers) {
        let released = |m: &Modifiers| MOD_KEYS.iter().any(|(_, get)| get(m) && !get(&modifiers));
        let stale: Vec<String> = self.held.iter().filter(|(_, m)| released(m)).map(|(k, _)| k.clone()).collect();
        for key in stale {
            self.held.retain(|(k, _)| *k != key);
            self.send_key(&key, false);
        }
        for (name, get) in MOD_KEYS {
            let (was, is) = (get(&self.modifiers), get(&modifiers));
            if was != is {
                self.send_key(name, is);
            }
        }
        self.modifiers = modifiers;
    }

    /// Releases every key and modifier, so none stays down in the guest when the console
    /// stops getting the keyboard.
    fn release_all(&mut self) {
        for (key, _) in std::mem::take(&mut self.held) {
            self.send_key(&key, false);
        }
        self.sync_modifiers(Modifiers::default());
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.buttons |= Self::button_bit(ev.button);
        self.send_pointer(ev.position);
    }

    fn on_mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.buttons &= !Self::button_bit(ev.button);
        self.send_pointer(ev.position);
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, _: &mut Context<Self>) {
        self.send_pointer(ev.position);
    }

    fn on_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, _: &mut Context<Self>) {
        let (dx, dy) = match ev.delta {
            ScrollDelta::Lines(p) => (-p.x, -p.y),
            ScrollDelta::Pixels(p) => (-p.x.as_f32() / 40.0, -p.y.as_f32() / 40.0),
        };
        let (dx, dy) = (dx.round() as i32, dy.round() as i32);
        if dx == 0 && dy == 0 {
            return;
        }
        if let Some(rfb) = self.machine.rfb.lock().as_ref() {
            if let Some((x, y)) = self.to_guest(ev.position) {
                let _ = rfb.scroll(x, y, dx, dy);
            }
        } else {
            self.machine.agent_input(&Message::Scroll { dx: dx * 120, dy: dy * 120 });
        }
    }

    /// Asks the guest to take the view's size, once it has been stable for a moment.
    fn maybe_resize(&mut self) {
        let b = self.bounds.get();
        let (w, h) = ((b.size.width.as_f32() * self.scale) as u32 & !7, (b.size.height.as_f32() * self.scale) as u32 & !7);
        if w < 320 || h < 200 || (w, h) == self.fb_size {
            return;
        }
        match self.last_resize {
            Some((lw, lh, at)) if (lw, lh) == (w, h) => {
                if at.elapsed() > Duration::from_millis(400) {
                    // Done until the size changes; if no agent took it, ask again in 2 s.
                    let retry = if self.machine.resize_display(w, h, (self.scale * 1000.0) as u32) { 3600 } else { 2 };
                    self.last_resize = Some((w, h, Instant::now() + Duration::from_secs(retry)));
                }
            }
            Some((_, _, at)) if at > Instant::now() => {
                self.last_resize = Some((w, h, Instant::now()));
            }
            _ => self.last_resize = Some((w, h, Instant::now())),
        }
    }
}

impl Focusable for ConsoleView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ConsoleView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scale = window.scale_factor();
        // A focus change redraws the window: let go of the keys when the console lost it.
        if !self.focus.is_focused(window) && (!self.held.is_empty() || self.modifiers != Modifiers::default()) {
            self.release_all();
        }
        self.refresh_image(window, cx);
        self.maybe_resize();
        let bounds = self.bounds.clone();
        let screen = match &self.image {
            Some(image) => img(image.clone()).size_full().object_fit(ObjectFit::Contain).into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child(if self.machine.display.lock().is_some() {
                    "Waiting for the screen…"
                } else {
                    "No display: this machine shows its screen elsewhere (QEMU's window or a monitor on its GPU)."
                })
                .into_any_element(),
        };
        div()
            .id("console")
            .track_focus(&self.focus)
            .key_context("Console")
            .size_full()
            .bg(gpui::black())
            .relative()
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_modifiers_changed(cx.listener(Self::on_modifiers))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(screen)
            .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
    }
}
