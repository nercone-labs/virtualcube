//! The status bar at the bottom, and the notifications above it.

use super::{Tab, Workspace};
use crate::ui::{Button, IconName, icon, indicator, kbd, theme};
use gpui::{Context, Focusable, SharedString, Window, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_status_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let caps = &self.hw.caps;
        let ok = caps.kvm && caps.qemu.is_some();
        let running = self.running.len();
        // The guest has the keyboard: say how to get it back.
        let console_focused =
            self.active_machine().and_then(|id| self.running.get(&id)).is_some_and(|r| r.console.read(cx).focus_handle(cx).is_focused(window));
        let headsets = self.running.values().filter(|r| r.headset.is_some()).count();
        let vr_label: SharedString = match (&self.hw.xr_runtime, headsets) {
            (_, n) if n > 0 => format!("In headset: {n}").into(),
            (Some(r), _) => r.name.clone().into(),
            (None, _) if !self.hw.vr.is_empty() => "Headset connected".into(),
            (None, _) => "No OpenXR runtime".into(),
        };
        let item = |id: &'static str| {
            div().id(id).flex().items_center().gap_1().px_1p5().h(px(20.)).rounded(px(3.)).cursor_pointer().hover(|s| s.bg(theme::element_hover()))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(26.))
            .px_1()
            .bg(theme::chrome())
            .border_t_1()
            .border_color(theme::border())
            .text_size(theme::ui_text_small())
            .text_color(theme::text_muted())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(Button::icon_only("status-sidebar", IconName::Sidebar).compact().selected(self.sidebar_open).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.sidebar_open = !this.sidebar_open;
                            cx.notify();
                        },
                    )))
                    .child(
                        item("status-host")
                            .on_click(cx.listener(|this, _, window, cx| this.open(Tab::Host, window, cx)))
                            .child(indicator(if ok { theme::success() } else { theme::error() }))
                            .child(match &caps.qemu {
                                Some((_, v)) if caps.kvm => format!("KVM · QEMU {}", v.split_whitespace().next().unwrap_or(v)),
                                Some(_) => "KVM unavailable".to_owned(),
                                None => "QEMU not found".to_owned(),
                            }),
                    )
                    .when(running > 0, |d| d.child(div().px_1p5().child(format!("{running} running")))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(console_focused, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .px_1p5()
                                .child(icon(IconName::Keyboard, theme::accent()))
                                .child("The guest has the keyboard")
                                .child(kbd("ctrl-alt-g")),
                        )
                    })
                    .child(
                        item("status-vr")
                            .on_click(cx.listener(|this, _, window, cx| this.open(Tab::Host, window, cx)))
                            .child(icon(IconName::Headset, if headsets > 0 { theme::accent() } else { theme::text_muted() }))
                            .child(vr_label),
                    ),
            )
    }

    pub(super) fn render_toasts(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div().absolute().bottom(px(34.)).right_2().flex().flex_col().gap_1p5().w(px(400.)).children(self.toasts.iter().map(|t| {
            let id = t.id;
            div()
                .id(SharedString::from(format!("toast-{id}")))
                .flex()
                .items_start()
                .gap_2()
                .p_2p5()
                .bg(theme::elevated())
                .border_1()
                .border_color(theme::border())
                .rounded(px(6.))
                .shadow_md()
                .child(div().pt(px(1.)).child(icon(t.severity.icon(), t.severity.color())))
                .child(div().flex_1().min_w_0().text_size(theme::ui_text()).child(t.text.clone()))
                .child(Button::icon_only(SharedString::from(format!("toast-close-{id}")), IconName::Close).compact().on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.toasts.retain(|t| t.id != id);
                        cx.notify();
                    },
                )))
        }))
    }
}
