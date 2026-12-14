//! The title bar: where you are (the machine of the active tab), what you can do to it, and
//! the window's own controls. Empty parts of it move the window, as a title bar does.

use super::{State, Tab, Workspace, frame};
use crate::actions::*;
use crate::ui::{Button, ButtonStyle, IconName, icon, indicator, kbd, theme};
use gpui::{Context, MouseButton, Window, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_title_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let decorated = frame::client_decorated(window);
        let machine = self.active_machine().and_then(|id| self.entry(id).map(|e| (id, e.config.name.clone())));
        let drag = |id: &'static str| {
            div().id(id).h_full().flex_1().when(decorated, |d| {
                d.on_mouse_down(MouseButton::Left, |ev, window, _| if ev.click_count == 2 { window.zoom_window() } else { window.start_window_move() })
            })
        };

        let left = div()
            .flex()
            .items_center()
            .gap_1()
            .child(Button::icon_only("toggle-sidebar", IconName::Sidebar).compact().selected(self.sidebar_open).on_click(cx.listener(|this, _, _, cx| {
                this.sidebar_open = !this.sidebar_open;
                cx.notify();
            })))
            .child(
                div()
                    .id("home")
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .px_1p5()
                    .h(px(22.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::element_hover()))
                    .on_click(cx.listener(|this, _, window, cx| this.open(Tab::Welcome, window, cx)))
                    .child(icon(IconName::Cube, theme::accent()))
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("VirtualCUBE")),
            )
            .when_some(machine.clone(), |d, (id, name)| {
                let state = self.state(id);
                d.child(icon(IconName::ChevronRight, theme::text_placeholder())).child(
                    div()
                        .id("title-machine")
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_1p5()
                        .h(px(22.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::element_hover()))
                        .on_click(cx.listener(move |this, _, window, cx| this.open(Tab::Settings(id), window, cx)))
                        .child(indicator(state.color()))
                        .child(name)
                        .child(div().text_size(theme::ui_text_small()).text_color(theme::text_muted()).child(state.label())),
                )
            });

        let search = div()
            .id("title-search")
            .flex()
            .items_center()
            .gap_2()
            .w(px(280.))
            .h(px(22.))
            .px_2()
            .rounded(px(4.))
            .bg(theme::element())
            .border_1()
            .border_color(theme::border_variant())
            .cursor_pointer()
            .hover(|s| s.bg(theme::element_hover()))
            .text_size(theme::ui_text_small())
            .text_color(theme::text_placeholder())
            .on_click(cx.listener(|this, _, window, cx| this.toggle_palette(window, cx)))
            .child(icon(IconName::Search, theme::text_placeholder()))
            .child(div().flex_1().child("Search commands and machines"))
            .child(kbd("ctrl-shift-p"));

        let controls = machine.map(|(id, _)| self.machine_controls(id, cx));

        div()
            .id("title-bar")
            .flex()
            .flex_none()
            .items_center()
            .h(px(36.))
            .pl_1p5()
            .pr_1p5()
            .gap_2()
            .bg(theme::chrome())
            .border_b_1()
            .border_color(theme::border())
            .child(left)
            .child(drag("title-drag-left"))
            .child(search)
            .child(drag("title-drag-right"))
            .children(controls)
            .when(decorated, |d| {
                d.child(frame::window_controls(
                    window,
                    cx.listener(|this, _, window, cx| {
                        if this.should_close(cx) {
                            window.remove_window();
                        }
                    }),
                ))
            })
    }

    /// Start, or pause, reset, shut down and turn off, and the headset: for the machine of the
    /// active tab.
    pub(super) fn machine_controls(&mut self, id: uuid::Uuid, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = self.state(id);
        let row = div().flex().items_center().gap_0p5();
        match state {
            State::Off => row
                .child(
                    Button::new("start", "Start")
                        .icon(IconName::Play)
                        .style(ButtonStyle::Filled)
                        .compact()
                        .on_click(cx.listener(move |this, _, window, cx| this.start(id, window, cx))),
                )
                .into_any_element(),
            State::Starting => row.child(Button::new("starting", "Starting…").compact().disabled(true)).into_any_element(),
            State::Running | State::Paused => {
                let paused = state == State::Paused;
                let headset = self.running.get(&id).is_some_and(|r| r.headset.is_some());
                row.child(
                    Button::icon_only("headset", IconName::Headset)
                        .compact()
                        .selected(headset)
                        .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(ToggleHeadsetView), cx))),
                )
                .child(div().w(px(1.)).h(px(16.)).mx_1().bg(theme::border()))
                .child(
                    Button::icon_only("pause", if paused { IconName::Play } else { IconName::Pause })
                        .compact()
                        .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(PauseMachine), cx))),
                )
                .child(
                    Button::icon_only("reset", IconName::Restart)
                        .compact()
                        .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(ResetMachine), cx))),
                )
                .child(
                    Button::icon_only("shutdown", IconName::Power)
                        .compact()
                        .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(ShutDownMachine), cx))),
                )
                .child(
                    Button::icon_only("off", IconName::Stop)
                        .compact()
                        .icon_color(theme::error())
                        .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(TurnOffMachine), cx))),
                )
                .into_any_element()
            }
        }
    }
}
