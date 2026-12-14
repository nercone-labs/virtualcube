//! The window's frame: the title bar, the sidebar, and (when VirtualCUBE draws the window's
//! decorations) its edges and buttons.

use super::{Pane, Route, State, Workspace, os_name};
use crate::actions::*;
use crate::i18n::{t, tf};
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Variant, badge, dot, icon, kbd, list_row};
use gpui::{AnyElement, Context, CursorStyle, Decorations, FontWeight, MouseButton, ResizeEdge, SharedString, Window, div, prelude::*, px};

/// How far into the window an edge can be grabbed.
const GRAB: f32 = 6.0;

/// Whether VirtualCUBE draws the window's decorations.
pub fn client_decorated(window: &Window) -> bool {
    matches!(window.window_decorations(), Decorations::Client { .. })
}

/// Thin areas along the edges and corners that resize the window, on the sides that are not
/// against a screen edge.
pub fn resize_handles(window: &Window) -> Vec<AnyElement> {
    let Decorations::Client { tiling } = window.window_decorations() else { return Vec::new() };
    if window.is_maximized() || window.is_fullscreen() {
        return Vec::new();
    }
    let g = px(GRAB);
    let c = px(GRAB * 3.0);
    let edge = |id: &'static str, edge: ResizeEdge, cursor: CursorStyle| {
        div().id(id).absolute().cursor(cursor).occlude().on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
    };
    let mut out = Vec::new();
    if !tiling.top {
        out.push(edge("resize-t", ResizeEdge::Top, CursorStyle::ResizeUpDown).top_0().left(c).right(c).h(g).into_any_element());
    }
    if !tiling.bottom {
        out.push(edge("resize-b", ResizeEdge::Bottom, CursorStyle::ResizeUpDown).bottom_0().left(c).right(c).h(g).into_any_element());
    }
    if !tiling.left {
        out.push(edge("resize-l", ResizeEdge::Left, CursorStyle::ResizeLeftRight).left_0().top(c).bottom(c).w(g).into_any_element());
    }
    if !tiling.right {
        out.push(edge("resize-r", ResizeEdge::Right, CursorStyle::ResizeLeftRight).right_0().top(c).bottom(c).w(g).into_any_element());
    }
    if !tiling.top && !tiling.left {
        out.push(edge("resize-tl", ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight).top_0().left_0().size(c).into_any_element());
    }
    if !tiling.top && !tiling.right {
        out.push(edge("resize-tr", ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft).top_0().right_0().size(c).into_any_element());
    }
    if !tiling.bottom && !tiling.left {
        out.push(edge("resize-bl", ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft).bottom_0().left_0().size(c).into_any_element());
    }
    if !tiling.bottom && !tiling.right {
        out.push(edge("resize-br", ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight).bottom_0().right_0().size(c).into_any_element());
    }
    out
}

impl Workspace {
    pub(super) fn render_title_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = p();
        let decorated = client_decorated(window);
        let drag = |id: &'static str| {
            div().id(id).h_full().flex_1().min_w(px(16.)).when(decorated, |d| {
                d.on_mouse_down(MouseButton::Left, |ev, window, _| if ev.click_count == 2 { window.zoom_window() } else { window.start_window_move() })
            })
        };

        let crumb: Option<(SharedString, Option<State>)> = match self.route {
            Route::Library => None,
            Route::Machine(id, _) => self.entry(id).map(|e| (e.config.name.clone().into(), Some(self.state(id)))),
            Route::NewMachine => Some((t("New machine").into(), None)),
            Route::Host => Some((t("Host").into(), None)),
            Route::Preferences => Some((t("Preferences").into(), None)),
        };

        let left = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .child(
                Button::icon_only("toggle-sidebar", Icon::Sidebar)
                    .size(crate::ui::Size::Small)
                    .selected(self.prefs.sidebar)
                    .tooltip(t("Sidebar"))
                    .shortcut(keys::SIDEBAR)
                    .on_click(cx.listener(|this, _, window, cx| this.set_prefs(window, cx, |p| p.sidebar = !p.sidebar))),
            )
            .child(
                Button::icon_only("go-back", Icon::ArrowLeft)
                    .size(crate::ui::Size::Small)
                    .disabled(self.history.is_empty())
                    .tooltip(t("Back"))
                    .shortcut("alt-left")
                    .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
            )
            .child(
                div()
                    .id("home")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .h(px(26.))
                    .rounded(theme::radius())
                    .cursor_pointer()
                    .hover(|s| s.bg(th.element_hover))
                    .on_click(cx.listener(|this, _, window, cx| this.go(Route::Library, window, cx)))
                    .child(icon(Icon::Logo, th.accent))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("VirtualCUBE")),
            )
            .when_some(crumb, |d, (name, state)| {
                d.child(icon(Icon::ChevronRight, th.text_faint).size(px(14.))).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                        .when_some(state, |d, s| d.child(badge(s.label(), s.color()))),
                )
            });

        let search = div()
            .id("title-search")
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .w(px(300.))
            .h(px(28.))
            .px_2p5()
            .rounded(theme::radius())
            .bg(th.element)
            .border_1()
            .border_color(th.border)
            .cursor_pointer()
            .hover(|s| s.border_color(th.border_strong))
            .text_size(theme::text_small())
            .text_color(th.text_faint)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_palette(window, cx)))
            .child(icon(Icon::Search, th.text_faint).size(px(14.)))
            .child(div().flex_1().truncate().child(t("Search machines and commands")))
            .child(kbd(keys::PALETTE));

        let right = div().flex().items_center().gap_1().child(
            Button::icon_only("new-machine", Icon::Plus)
                .size(crate::ui::Size::Small)
                .tooltip(t("New machine"))
                .shortcut(keys::NEW)
                .on_click(cx.listener(|this, _, window, cx| this.go(Route::NewMachine, window, cx))),
        );

        div()
            .id("title-bar")
            .flex()
            .flex_none()
            .items_center()
            .h(px(42.))
            .px_2()
            .gap_2()
            .bg(th.panel)
            .border_b_1()
            .border_color(th.border)
            // Two halves of the same width, so the search sits in the middle of the bar.
            .child(div().flex().flex_1().min_w_0().items_center().gap_2().child(left).child(drag("title-drag-left")))
            .child(search)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(drag("title-drag-right"))
                    .child(right)
                    .when(decorated, |d| d.child(self.window_controls(window, cx))),
            )
    }

    /// Minimise, maximise (or restore) and close.
    fn window_controls(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = p();
        let controls = window.window_controls();
        let maximized = window.is_maximized();
        div()
            .flex()
            .items_center()
            .gap_1()
            .pl_2()
            .ml_1()
            .border_l_1()
            .border_color(th.border)
            .when(controls.minimize, |d| {
                d.child(Button::icon_only("win-min", Icon::Minimize).size(crate::ui::Size::Small).on_click(|_, window, _| window.minimize_window()))
            })
            .when(controls.maximize, |d| {
                d.child(
                    Button::icon_only("win-max", if maximized { Icon::Restore } else { Icon::Maximize })
                        .size(crate::ui::Size::Small)
                        .on_click(|_, window, _| window.zoom_window()),
                )
            })
            .child(
                div()
                    .id("win-close")
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::radius())
                    .cursor_pointer()
                    .hover(|s| s.bg(th.danger))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.should_close(window, cx) {
                            window.remove_window();
                        }
                    }))
                    .child(icon(Icon::Close, th.text_muted)),
            )
    }

    /// Start, or pause, shut down and turn off: for one machine. `compact` drops the labels.
    pub(super) fn power_controls(&mut self, id: uuid::Uuid, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let state = self.state(id);
        let size = if compact { crate::ui::Size::Small } else { crate::ui::Size::Medium };
        let row = div().flex().items_center().gap_1();
        match state {
            State::Off => row
                .child(
                    Button::new(SharedString::from(format!("start-{id}")), t("Start"))
                        .icon(Icon::Play)
                        .variant(Variant::Primary)
                        .size(size)
                        .tooltip(t("Start"))
                        .shortcut(keys::START)
                        .on_click(cx.listener(move |this, _, window, cx| this.start(id, window, cx))),
                )
                .into_any_element(),
            State::Starting => {
                row.child(Button::new(SharedString::from(format!("starting-{id}")), t("Starting…")).size(size).disabled(true)).into_any_element()
            }
            State::Elsewhere => row.into_any_element(),
            State::Stopping => {
                row.child(Button::new(SharedString::from(format!("stopping-{id}")), t("Shutting down…")).size(size).disabled(true)).into_any_element()
            }
            State::Running | State::Paused => {
                let paused = state == State::Paused;
                row.child(
                    Button::icon_only(SharedString::from(format!("pause-{id}")), if paused { Icon::Play } else { Icon::Pause })
                        .size(size)
                        .tooltip(if paused { t("Resume") } else { t("Pause") })
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_pause(id, cx))),
                )
                .child(
                    Button::icon_only(SharedString::from(format!("shutdown-{id}")), Icon::Power)
                        .size(size)
                        .tooltip(t("Shut down"))
                        .on_click(cx.listener(move |this, _, _, cx| this.shut_down(id, cx))),
                )
                .child(
                    Button::icon_only(SharedString::from(format!("off-{id}")), Icon::Stop).size(size).icon_color(p().danger).tooltip(t("Turn off")).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.dialog = Some(super::overlays::Dialog::TurnOff(id));
                            cx.notify();
                        }),
                    ),
                )
                .into_any_element()
            }
        }
    }

    pub(super) fn render_sidebar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = p();
        let route = self.route;
        let nav = |id: &'static str, ic: Icon, label: &'static str, target: Route, selected: bool, cx: &mut Context<Self>| {
            list_row(id, selected)
                .on_click(cx.listener(move |this, _, window, cx| this.go(target, window, cx)))
                .child(icon(ic, if selected { p().accent } else { p().text_muted }))
                .child(div().flex_1().child(label))
        };
        let running = self.running.len();
        let machines = self.entries.iter().map(|e| {
            let id = e.config.id;
            let state = self.state(id);
            let selected = self.current_machine() == Some(id);
            list_row(SharedString::from(format!("side-{id}")), selected)
                .h(px(44.))
                .on_click(cx.listener(move |this, _, window, cx| this.open_machine(id, window, cx)))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .size(px(28.))
                        .rounded(theme::radius())
                        .bg(if selected { th.accent.opacity(0.2) } else { th.element })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(if e.config.os == vcube_core::config::GuestOs::Windows { Icon::Grid } else { Icon::Terminal }, th.text_muted).size(px(14.)))
                        .child(div().absolute().right(px(-2.)).bottom(px(-2.)).p(px(2.)).rounded_full().bg(th.panel).child(dot(state.color()))),
                )
                .child(div().flex().flex_col().flex_1().min_w_0().child(div().truncate().text_color(th.text).child(e.config.name.clone())).child(
                    div().truncate().text_size(theme::text_xsmall()).text_color(th.text_faint).child(format!("{} · {}", state.label(), os_name(e.config.os))),
                ))
                .into_any_element()
        });
        let machines: Vec<AnyElement> = machines.collect();
        div()
            .id("sidebar")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(248.))
            .h_full()
            .bg(th.panel)
            .border_r_1()
            .border_color(th.border)
            .child(div().flex().flex_col().gap(px(2.)).p_2().child(nav("nav-library", Icon::Grid, t("Library"), Route::Library, route == Route::Library, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .text_size(theme::text_xsmall())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(th.text_faint)
                    .child(t("MACHINES"))
                    .when(running > 0, |d| d.child(badge(tf("{n} running", &[("n", &running)]), th.success))),
            )
            .child(
                div().id("sidebar-machines").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().gap(px(2.)).px_2().children(machines).child(
                    list_row("side-new", route == Route::NewMachine)
                        .h(px(40.))
                        .on_click(cx.listener(|this, _, window, cx| this.go(Route::NewMachine, window, cx)))
                        .child(
                            div()
                                .flex_none()
                                .size(px(28.))
                                .rounded(theme::radius())
                                .border_1()
                                .border_dashed()
                                .border_color(th.border_strong)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(Icon::Plus, th.text_muted).size(px(14.))),
                        )
                        .child(t("New machine")),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p_2()
                    .border_t_1()
                    .border_color(th.border)
                    .child(nav("nav-host", Icon::Server, t("Host"), Route::Host, route == Route::Host, cx))
                    .child(nav("nav-prefs", Icon::Settings, t("Preferences"), Route::Preferences, route == Route::Preferences, cx)),
            )
    }

    /// The tabs of a machine's page.
    pub(super) fn pane_tabs(&mut self, id: uuid::Uuid, pane: Pane, cx: &mut Context<Self>) -> impl IntoElement {
        let th = p();
        let has_screen = self.running.get(&id).is_some_and(|r| r.screen.is_some());
        let tab = |label: &'static str, ic: Icon, target: Pane, keys: &'static str, enabled: bool, cx: &mut Context<Self>| {
            let selected = pane == target;
            div()
                .id(SharedString::from(format!("pane-{label}")))
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .h(px(34.))
                .border_b_2()
                .border_color(if selected { th.accent } else { gpui::transparent_black() })
                .text_color(if selected { th.text } else { th.text_muted })
                .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                .when(enabled && !selected, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.text_color(th.text))
                        .on_click(cx.listener(move |this, _, window, cx| this.go(Route::Machine(id, target), window, cx)))
                })
                .when(!enabled, |d| d.opacity(0.45))
                .tooltip(move |_, cx| crate::ui::Tooltip::view(label.into(), Some(keys.into()), cx))
                .child(icon(ic, if selected { th.accent } else { th.text_muted }).size(px(15.)))
                .child(label)
        };
        div()
            .flex()
            .items_end()
            .gap_1()
            .child(tab(t("Screen"), Icon::Monitor, Pane::Screen, keys::SCREEN, has_screen, cx))
            .child(tab(t("Overview"), Icon::Activity, Pane::Overview, keys::OVERVIEW, true, cx))
            .child(tab(t("Settings"), Icon::Sliders, Pane::Settings, keys::SETTINGS, true, cx))
    }
}
