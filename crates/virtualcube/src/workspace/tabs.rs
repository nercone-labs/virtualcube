//! The tabs in the middle: what each is, the tab bar, and the views of the simple ones.

use super::{State, Workspace, gib, os_name};
use crate::actions::BINDINGS;
use crate::ui::{Button, ButtonStyle, IconName, icon, indicator, kbd, muted, theme};
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Welcome,
    Host,
    NewMachine,
    /// A machine's screen.
    Screen(Uuid),
    /// A machine's settings.
    Settings(Uuid),
}

impl Tab {
    pub fn machine(self) -> Option<Uuid> {
        match self {
            Self::Screen(id) | Self::Settings(id) => Some(id),
            _ => None,
        }
    }
}

impl Workspace {
    fn tab_title(&self, tab: Tab) -> (IconName, String) {
        let name = |id: Uuid| self.entry(id).map(|e| e.config.name.clone()).unwrap_or_else(|| "Removed".into());
        match tab {
            Tab::Welcome => (IconName::Home, "Welcome".into()),
            Tab::Host => (IconName::Server, "Host".into()),
            Tab::NewMachine => (IconName::Plus, "New machine".into()),
            Tab::Screen(id) => (IconName::Monitor, name(id)),
            Tab::Settings(id) => (IconName::Settings, format!("{} — Settings", name(id))),
        }
    }

    pub(super) fn render_tab_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs: Vec<AnyElement> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, &tab)| {
                let selected = i == self.active;
                let (name, title) = self.tab_title(tab);
                let dot = tab.machine().map(|id| self.state(id)).filter(|s| *s != State::Off);
                div()
                    .id(SharedString::from(format!("tab-{i}")))
                    .group("tab")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1p5()
                    .h_full()
                    .pl_3()
                    .pr_1()
                    .border_r_1()
                    .border_color(theme::border())
                    .cursor_pointer()
                    .when(selected, |d| d.bg(theme::editor()).text_color(theme::text()).mb(px(-1.)))
                    .when(!selected, |d| d.text_color(theme::text_muted()).hover(|s| s.bg(theme::element_hover())))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.active = i;
                        this.focus_active(window, cx);
                        cx.notify();
                    }))
                    .child(icon(name, if selected { theme::text() } else { theme::text_muted() }))
                    .child(div().max_w(px(220.)).truncate().child(title))
                    .children(dot.map(|s| indicator(s.color())))
                    .child(
                        div()
                            .id(SharedString::from(format!("tab-close-{i}")))
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(3.))
                            .when(!selected, |d| d.invisible().group_hover("tab", |s| s.visible()))
                            .hover(|s| s.bg(theme::element_selected()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(i, window, cx);
                            }))
                            .child(icon(IconName::Close, theme::text_muted()).size(px(12.))),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_none()
            .h(px(32.))
            .bg(theme::panel())
            .border_b_1()
            .border_color(theme::border())
            .child(div().id("tabs").flex().h_full().flex_1().min_w_0().overflow_x_scroll().children(tabs))
            .child(div().flex().items_center().px_1().border_l_1().border_color(theme::border()).child(
                Button::icon_only("tab-new", IconName::Plus).compact().on_click(cx.listener(|this, _, window, cx| this.open(Tab::NewMachine, window, cx))),
            ))
    }

    pub(super) fn render_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let body = match self.tabs.get(self.active).copied() {
            None => self.render_empty(cx),
            Some(Tab::Welcome) => self.render_welcome(cx),
            Some(Tab::Host) => self.render_host(cx).into_any_element(),
            Some(Tab::NewMachine) => self.render_new_machine(cx).into_any_element(),
            Some(Tab::Settings(id)) => self.render_settings(id, window, cx),
            Some(Tab::Screen(id)) => match self.running.get(&id) {
                Some(r) => r.console.clone().into_any_element(),
                None => self.render_screen_off(id, cx),
            },
        };
        div().flex_1().min_h_0().child(body).into_any_element()
    }

    fn render_empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(icon(IconName::Cube, theme::border()).size(px(56.)))
            .child(
                div().flex().flex_col().gap_1p5().children(
                    BINDINGS.iter().take(5).map(|(keys, what)| div().flex().justify_between().gap_8().w(px(260.)).child(muted(*what)).child(kbd(*keys))),
                ),
            )
            .child(Button::new("empty-welcome", "Welcome").on_click(cx.listener(|this, _, window, cx| this.open(Tab::Welcome, window, cx))))
            .into_any_element()
    }

    fn render_welcome(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let caps = &self.hw.caps;
        let blockers = caps.blockers();
        let action = |id: &'static str, name: IconName, label: &'static str, keys: &'static str, tab: Tab| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(30.))
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::element_hover()))
                .on_click(cx.listener(move |this, _, window, cx| this.open(tab, window, cx)))
                .child(icon(name, theme::text_muted()))
                .child(div().flex_1().child(label))
                .when(!keys.is_empty(), |d| d.child(kbd(keys)))
        };
        let recent = self.entries.iter().take(6).map(|e| {
            let id = e.config.id;
            let state = self.state(id);
            div()
                .id(SharedString::from(format!("welcome-{id}")))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(30.))
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::element_hover()))
                .on_click(cx.listener(move |this, _, window, cx| this.select_machine(id, window, cx)))
                .child(indicator(state.color()))
                .child(div().flex_1().truncate().child(e.config.name.clone()))
                .child(muted(format!("{} · {}", os_name(e.config.os), gib(e.config.memory.size_mib))))
        });
        div()
            .id("welcome")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(520.))
                    .pt(px(72.))
                    .pb_8()
                    .flex()
                    .flex_col()
                    .gap_6()
                    .child(
                        div().flex().items_center().gap_3().child(icon(IconName::Cube, theme::accent()).size(px(40.))).child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_size(px(22.)).font_weight(gpui::FontWeight::SEMIBOLD).child("VirtualCUBE"))
                                .child(muted(format!("Virtual machines on KVM · version {}", env!("CARGO_PKG_VERSION")))),
                        ),
                    )
                    .children(blockers.into_iter().map(|b| crate::ui::callout(crate::ui::Severity::Error, b)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(crate::ui::group_title("Get started"))
                            .child(action("w-new", IconName::Plus, "New machine", "ctrl-n", Tab::NewMachine))
                            .child(action("w-host", IconName::Server, "Host and hardware", "", Tab::Host))
                            .child(
                                div()
                                    .id("w-palette")
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .h(px(30.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::element_hover()))
                                    .on_click(cx.listener(|this, _, window, cx| this.toggle_palette(window, cx)))
                                    .child(icon(IconName::Terminal, theme::text_muted()))
                                    .child(div().flex_1().child("Command palette"))
                                    .child(kbd("ctrl-shift-p")),
                            ),
                    )
                    .when(!self.entries.is_empty(), |d| d.child(div().flex().flex_col().gap_0p5().child(crate::ui::group_title("Machines")).children(recent)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(crate::ui::group_title("Keys"))
                            .children(BINDINGS.iter().map(|(keys, what)| div().flex().justify_between().px_2().child(muted(*what)).child(kbd(*keys)))),
                    ),
            )
            .into_any_element()
    }

    fn render_screen_off(&mut self, id: Uuid, cx: &mut Context<Self>) -> AnyElement {
        let state = self.state(id);
        let name = self.entry(id).map(|e| e.config.name.clone()).unwrap_or_default();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .bg(gpui::black())
            .child(icon(IconName::Monitor, theme::border()).size(px(48.)))
            .child(div().text_color(theme::text_muted()).child(if state == State::Starting {
                format!("{name} is starting…")
            } else {
                format!("{name} is off.")
            }))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("screen-start", "Start")
                            .icon(IconName::Play)
                            .style(ButtonStyle::Filled)
                            .disabled(state != State::Off)
                            .key_hint("ctrl-enter")
                            .on_click(cx.listener(move |this, _, window, cx| this.start(id, window, cx))),
                    )
                    .child(
                        Button::new("screen-settings", "Settings")
                            .icon(IconName::Settings)
                            .on_click(cx.listener(move |this, _, window, cx| this.open(Tab::Settings(id), window, cx))),
                    ),
            )
            .into_any_element()
    }
}
