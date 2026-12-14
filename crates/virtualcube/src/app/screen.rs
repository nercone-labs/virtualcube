//! A running machine's screen, and the keyboard and pointer that go to it.
//!
//! The view redraws when the guest's picture changes, not on a timer: it awaits the display's
//! signal, and GPUI folds every change before the next frame into one redraw. Each redraw
//! uploads the picture once and paints it at a whole number of device pixels, so a guest at
//! the window's size is shown pixel for pixel.

use crate::actions::*;
use crate::i18n::t;
use crate::input::{self, Layout};
use crate::prefs::Scaling;
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Size, icon, kbd, separator};
use gpui::{
    App, Bounds, Context, Corners, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, ScrollDelta, ScrollEvent, Subscription, Task, Window, canvas, div, point, prelude::*, px, size,
};
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use vcube_vmm::rfb::button;
use vcube_vmm::{Display, Machine};

/// Modifier keys, kept in step with the window's modifier state.
type ModifierKey = (u16, fn(&Modifiers) -> bool);

const MODIFIERS: [ModifierKey; 4] =
    [(input::code::LEFTSHIFT, |m| m.shift), (input::code::LEFTCTRL, |m| m.control), (input::code::LEFTALT, |m| m.alt), (input::code::LEFTMETA, |m| m.platform)];

/// Key names the window gives modifier keys themselves; they are followed through the
/// modifier state instead.
fn is_modifier_name(name: &str) -> bool {
    matches!(
        name,
        "shift"
            | "control"
            | "alt"
            | "platform"
            | "shift_l"
            | "shift_r"
            | "control_l"
            | "control_r"
            | "alt_l"
            | "alt_r"
            | "super_l"
            | "super_r"
            | "meta_l"
            | "meta_r"
    )
}

pub struct ScreenView {
    machine: Arc<Machine>,
    display: Arc<Display>,
    focus: FocusHandle,
    image: Option<Arc<RenderImage>>,
    image_generation: u64,
    /// The picture's size when `image` was made.
    picture: (u32, u32),
    /// Where the view is, and where in it the picture is drawn.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    picture_rect: Rc<Cell<Bounds<Pixels>>>,
    scale_factor: Rc<Cell<f32>>,
    scaling: Scaling,
    layout: Layout,
    modifiers: Modifiers,
    /// Keys pressed in the guest and not yet released, with the modifiers they were pressed
    /// with: a platform can lose a key's release (X11 with an input method), so a key is also
    /// released when a modifier it was pressed with is, and everything when the view loses
    /// the keyboard.
    held: Vec<(u16, Modifiers)>,
    buttons: u8,
    scroll: (f32, f32),
    /// The size last asked of the guest, and the pending request.
    asked: Option<(u32, u32)>,
    resize: Option<Task<()>>,
    /// The pointer is over the top of the screen: the toolbar shows.
    toolbar: bool,
    _watch: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl ScreenView {
    pub fn new(machine: Arc<Machine>, display: Arc<Display>, scaling: Scaling, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let signal = display.signal().clone();
        let watch = cx.spawn(async move |this, cx| {
            let mut seen = 0;
            while let Some(next) = signal.changed(seen).await {
                seen = next;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
                // GPUI draws at most once a frame anyway; this only spares wake-ups when the
                // guest sends many small updates.
                cx.background_executor().timer(Duration::from_millis(3)).await;
            }
        });
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.on_blur(&focus, window, |this, _, cx| {
                this.release_all();
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.release_all();
                    cx.notify();
                }
            }),
        ];
        Self {
            machine,
            display,
            focus,
            image: None,
            image_generation: 0,
            picture: (0, 0),
            bounds: Rc::default(),
            picture_rect: Rc::default(),
            scale_factor: Rc::new(Cell::new(1.0)),
            scaling,
            layout,
            modifiers: Modifiers::default(),
            held: Vec::new(),
            buttons: 0,
            scroll: (0.0, 0.0),
            asked: None,
            resize: None,
            toolbar: false,
            _watch: watch,
            _subscriptions: subscriptions,
        }
    }

    pub fn configure(&mut self, scaling: Scaling, layout: Layout, cx: &mut Context<Self>) {
        if self.layout != layout {
            self.release_all();
        }
        self.scaling = scaling;
        self.layout = layout;
        cx.notify();
    }

    /// Makes a new image when the picture changed, dropping the old one from the GPU.
    fn refresh_image(&mut self, window: &mut Window, cx: &mut App) {
        let generation = self.display.generation();
        if generation == self.image_generation && self.image.is_some() {
            return;
        }
        let Some((generation, w, h, pixels)) = self.display.snapshot() else {
            if let Some(old) = self.image.take() {
                cx.drop_image(old, Some(window));
            }
            self.image_generation = generation;
            return;
        };
        // RenderImage takes BGRA, which the display holds; image's buffer only carries it.
        let Some(buffer) = image::RgbaImage::from_raw(w, h, pixels) else { return };
        let new = Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(buffer), 1)));
        if let Some(old) = self.image.replace(new) {
            cx.drop_image(old, Some(window));
        }
        self.picture = (w, h);
        self.image_generation = generation;
    }

    /// Where the picture goes in `bounds`: as large as fits (or pixel for pixel), centred, on
    /// whole device pixels.
    fn place(bounds: Bounds<Pixels>, picture: (u32, u32), scaling: Scaling, scale_factor: f32) -> Bounds<Pixels> {
        let (w, h) = (picture.0 as f32, picture.1 as f32);
        if w <= 0.0 || h <= 0.0 {
            return bounds;
        }
        let (bw, bh) = (bounds.size.width.as_f32() * scale_factor, bounds.size.height.as_f32() * scale_factor);
        let fit = (bw / w).min(bh / h);
        let factor = match scaling {
            Scaling::Native if fit >= 1.0 => 1.0,
            // Whole multiples stay sharp when the picture is much smaller than the window.
            _ if fit >= 2.0 => fit.floor(),
            _ => fit,
        };
        let (dw, dh) = ((w * factor).round(), (h * factor).round());
        let ox = ((bw - dw) / 2.0).round();
        let oy = ((bh - dh) / 2.0).round();
        Bounds::new(point(bounds.origin.x + px(ox / scale_factor), bounds.origin.y + px(oy / scale_factor)), size(px(dw / scale_factor), px(dh / scale_factor)))
    }

    /// Where a window position falls on the guest's screen, in its pixels.
    fn to_guest(&self, pos: Point<Pixels>) -> Option<(u32, u32)> {
        let r = self.picture_rect.get();
        let (w, h) = self.picture;
        if w == 0 || h == 0 || r.size.width <= px(0.) || r.size.height <= px(0.) {
            return None;
        }
        let x = ((pos.x - r.origin.x).as_f32() / r.size.width.as_f32() * w as f32).clamp(0.0, w as f32 - 1.0);
        let y = ((pos.y - r.origin.y).as_f32() / r.size.height.as_f32() * h as f32).clamp(0.0, h as f32 - 1.0);
        Some((x as u32, y as u32))
    }

    fn send_pointer(&self, pos: Point<Pixels>) {
        if let Some((x, y)) = self.to_guest(pos) {
            self.machine.pointer(x, y, self.buttons);
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let name = ev.keystroke.key.as_str();
        // Key events carry the modifiers too: a platform may not report a modifier change
        // before the key it changes (X11 sends none to a window without keyboard focus).
        let mut modifiers = ev.keystroke.modifiers;
        if is_modifier_name(name) {
            self.sync_modifiers(modifiers);
            return;
        }
        let key = if name == "iso_level3_shift" { Some(input::GuestKey { evdev: 100, shifted: false }) } else { input::guest_key(name, self.layout) };
        let Some(key) = key else {
            log::debug!("no guest key for {name:?}");
            return;
        };
        modifiers.shift |= key.shifted;
        self.sync_modifiers(modifiers);
        if !self.held.iter().any(|(k, _)| *k == key.evdev) {
            self.held.push((key.evdev, modifiers));
        }
        self.machine.key(key.evdev, input::keysym(name, modifiers.shift), true);
    }

    fn on_key_up(&mut self, ev: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let name = ev.keystroke.key.as_str();
        if is_modifier_name(name) {
            self.sync_modifiers(ev.keystroke.modifiers);
            return;
        }
        let key = if name == "iso_level3_shift" { Some(input::GuestKey { evdev: 100, shifted: false }) } else { input::guest_key(name, self.layout) };
        if let Some(key) = key
            && let Some(i) = self.held.iter().position(|(k, _)| *k == key.evdev)
        {
            self.held.remove(i);
            self.machine.key(key.evdev, input::keysym(name, self.modifiers.shift), false);
        }
    }

    fn on_modifiers(&mut self, ev: &ModifiersChangedEvent, _: &mut Window, _: &mut Context<Self>) {
        self.sync_modifiers(ev.modifiers);
    }

    /// Presses or releases the guest's modifier keys to match `modifiers`, first releasing
    /// the keys pressed with a modifier that is now up.
    fn sync_modifiers(&mut self, modifiers: Modifiers) {
        let released = |m: &Modifiers| MODIFIERS.iter().any(|(_, get)| get(m) && !get(&modifiers));
        let stale: Vec<u16> = self.held.iter().filter(|(_, m)| released(m)).map(|(k, _)| *k).collect();
        for key in stale {
            self.held.retain(|(k, _)| *k != key);
            self.machine.key(key, 0, false);
        }
        for (code, get) in MODIFIERS {
            let (was, is) = (get(&self.modifiers), get(&modifiers));
            if was != is {
                self.machine.key(
                    code,
                    input::keysym(["shift", "control", "alt", "platform"][MODIFIERS.iter().position(|m| m.0 == code).unwrap_or(0)], false),
                    is,
                );
            }
        }
        self.modifiers = modifiers;
    }

    /// Releases every key, modifier and button, so none stays down in the guest when the
    /// view stops getting input.
    fn release_all(&mut self) {
        for (key, _) in std::mem::take(&mut self.held) {
            self.machine.key(key, 0, false);
        }
        self.sync_modifiers(Modifiers::default());
        if self.buttons != 0 {
            self.buttons = 0;
            let r = self.picture_rect.get();
            self.send_pointer(r.center());
        }
    }

    fn button_bit(button: MouseButton) -> u8 {
        match button {
            MouseButton::Left => button::LEFT,
            MouseButton::Middle => button::MIDDLE,
            MouseButton::Right => button::RIGHT,
            _ => 0,
        }
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            window.focus(&self.focus, cx);
            cx.notify();
        }
        self.buttons |= Self::button_bit(ev.button);
        self.send_pointer(ev.position);
    }

    fn on_mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.buttons &= !Self::button_bit(ev.button);
        self.send_pointer(ev.position);
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.send_pointer(ev.position);
        let near_top = ev.position.y - self.bounds.get().origin.y < px(56.);
        if near_top != self.toolbar {
            self.toolbar = near_top;
            cx.notify();
        }
    }

    fn on_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, _: &mut Context<Self>) {
        // Touchpads scroll in pixels, a little at a time: gather them into notches.
        match ev.delta {
            ScrollDelta::Lines(l) => {
                self.scroll.0 -= l.x;
                self.scroll.1 -= l.y;
            }
            ScrollDelta::Pixels(d) => {
                self.scroll.0 -= d.x.as_f32() / 40.0;
                self.scroll.1 -= d.y.as_f32() / 40.0;
            }
        }
        // A few notches at a time: a flood of them helps nobody, and the guest's wheel
        // events multiply them.
        let (dx, dy) = (self.scroll.0.trunc().clamp(-10.0, 10.0) as i32, self.scroll.1.trunc().clamp(-10.0, 10.0) as i32);
        if dx == 0 && dy == 0 {
            return;
        }
        // The part of a notch is kept for the next event; what is beyond the clamp is dropped.
        self.scroll = (self.scroll.0.fract(), self.scroll.1.fract());
        if let Some((x, y)) = self.to_guest(ev.position) {
            self.machine.scroll(x, y, dx, dy);
        }
    }

    /// Asks the guest to take the view's size once it has been steady for a moment.
    fn schedule_resize(&mut self, cx: &mut Context<Self>) {
        if !self.machine.entry.config.cube.auto_resize {
            return;
        }
        let b = self.bounds.get();
        let s = self.scale_factor.get();
        let (w, h) = (((b.size.width.as_f32() * s) as u32) & !7, ((b.size.height.as_f32() * s) as u32) & !7);
        if w < 640 || h < 400 || self.asked == Some((w, h)) {
            return;
        }
        self.asked = Some((w, h));
        let machine = self.machine.clone();
        self.resize = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            // Until someone takes it (the guest agent may not be up yet), ask again.
            for attempt in 0..30 {
                let m = machine.clone();
                let taken = cx.background_executor().spawn(async move { m.resize_display(w, h, (s * 1000.0) as u32) }).await;
                if taken || this.upgrade().is_none() {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(2 + attempt / 5)).await;
            }
        }));
    }

    fn render_toolbar(&self, window: &Window) -> impl IntoElement {
        let th = p();
        let focused = self.focus.is_focused(window);
        let paused = self.machine.state() == vcube_vmm::RunState::Paused;
        let tb = |id: &'static str, ic: Icon, tip: &'static str, keys: Option<&'static str>| {
            let mut b = Button::icon_only(id, ic).size(Size::Small).tooltip(tip);
            if let Some(k) = keys {
                b = b.shortcut(k);
            }
            b
        };
        div().absolute().top_2().left_0().right_0().flex().justify_center().child(
            div()
                .id("screen-toolbar")
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .rounded(theme::radius_large())
                .bg(th.elevated.opacity(0.94))
                .border_1()
                .border_color(th.border_strong)
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_1()
                        .text_size(theme::text_small())
                        .text_color(if focused { th.success } else { th.text_muted })
                        .child(icon(if focused { Icon::Keyboard } else { Icon::Pointer }, if focused { th.success } else { th.text_muted }).size(px(14.)))
                        .child(if focused { t("Input goes to the guest") } else { t("Click the screen to control it") }),
                )
                .when(focused, |d| d.child(kbd(keys::RELEASE)))
                .child(separator())
                .child(
                    tb("tb-cad", Icon::Keyboard, t("Send Ctrl+Alt+Delete"), Some("ctrl-alt-end"))
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(SendCtrlAltDel), cx)),
                )
                .child(
                    tb(
                        "tb-scale",
                        if self.scaling == Scaling::Fit { Icon::Shrink } else { Icon::Expand },
                        t("Fit or show pixel for pixel"),
                        Some("ctrl-alt-s"),
                    )
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleScaling), cx)),
                )
                .child(
                    tb("tb-full", if window.is_fullscreen() { Icon::Restore } else { Icon::Maximize }, t("Full screen"), Some("ctrl-alt-f"))
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleFullscreen), cx)),
                )
                .child(separator())
                .child(
                    tb("tb-pause", if paused { Icon::Play } else { Icon::Pause }, if paused { t("Resume") } else { t("Pause") }, None)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(PauseMachine), cx)),
                )
                .child(tb("tb-shutdown", Icon::Power, t("Shut down"), None).on_click(|_, window, cx| window.dispatch_action(Box::new(ShutDownMachine), cx))),
        )
    }
}

impl Focusable for ScreenView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ScreenView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = p();
        self.scale_factor.set(window.scale_factor());
        self.refresh_image(window, cx);
        self.schedule_resize(cx);
        let focused = self.focus.is_focused(window);

        let (bounds, rect, scale, picture, scaling) = (self.bounds.clone(), self.picture_rect.clone(), self.scale_factor.clone(), self.picture, self.scaling);
        let image = self.image.clone();
        let screen = canvas(
            move |b, _, _| {
                bounds.set(b);
                let r = Self::place(b, picture, scaling, scale.get());
                rect.set(r);
                r
            },
            move |_, r, window, _| {
                if let Some(image) = image {
                    let _ = window.paint_image(r, r, Corners::default(), image, 0, false);
                }
            },
        )
        .size_full();

        let waiting = (self.image.is_none()).then(|| {
            let text = if self.display.source() == vcube_vmm::display::Source::Qemu && !self.display.qemu_connected() {
                t("Connecting to the screen…")
            } else {
                t("Waiting for the guest's screen…")
            };
            div().absolute().inset_0().flex().items_center().justify_center().text_color(th.text_muted).child(text)
        });

        let hint = (!focused && self.image.is_some()).then(|| {
            div().absolute().bottom_4().left_0().right_0().flex().justify_center().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .rounded_full()
                    .bg(th.elevated.opacity(0.92))
                    .border_1()
                    .border_color(th.border_strong)
                    .text_size(theme::text_small())
                    .text_color(th.text_muted)
                    .child(icon(Icon::Pointer, th.text_muted).size(px(14.)))
                    .child(t("Click to control the machine")),
            )
        });

        div()
            .id("screen")
            .key_context("Screen")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(gpui::black())
            .when(focused, |d| d.cursor(gpui::CursorStyle::Arrow))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_modifiers_changed(cx.listener(Self::on_modifiers))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            // The toolbar goes when the pointer leaves the screen, also over its top edge.
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered && this.toolbar {
                    this.toolbar = false;
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(screen)
            .children(waiting)
            .children(hint)
            .when(self.toolbar, |d| d.child(self.render_toolbar(window)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn placement() {
        // Fit, letterboxed, centred.
        let r = ScreenView::place(b(0., 0., 1000., 1000.), (1920, 1080), Scaling::Fit, 1.0);
        assert_eq!((r.size.width, r.size.height), (px(1000.), px(563.)));
        assert_eq!(r.origin.y, px(219.));
        // Native when it fits, at HiDPI: 1920 device pixels are 960 logical ones.
        let r = ScreenView::place(b(0., 0., 1200., 800.), (1920, 1080), Scaling::Native, 2.0);
        assert_eq!((r.size.width, r.size.height), (px(960.), px(540.)));
        // A small picture in a large window is scaled by a whole factor.
        let r = ScreenView::place(b(0., 0., 2000., 1500.), (640, 480), Scaling::Fit, 1.0);
        assert_eq!(r.size.width, px(1920.));
    }
}
