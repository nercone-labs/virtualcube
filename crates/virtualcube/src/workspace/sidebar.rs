//! The dock on the left: the machines, then the host. Like Zed's project panel, a selected
//! row has a background and the focused one a border.

use super::{State, Tab, Workspace, gib, os_name};
use crate::ui::{Button, IconName, icon, indicator, list_item, panel_header, theme};
use gpui::{Context, SharedString, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.tabs.get(self.active).copied();
        let active_machine = self.active_machine();
        let running = self.entries.iter().filter(|e| self.running.contains_key(&e.config.id)).count();

        let machines = self.entries.iter().map(|e| {
            let id = e.config.id;
            let state = self.state(id);
            let detail = format!("{} · {} vCPU · {}", os_name(e.config.os), e.config.cpu.vcpus, gib(e.config.memory.size_mib));
            list_item(SharedString::from(format!("vm-{id}")), active_machine == Some(id))
                .py_1()
                .on_click(cx.listener(move |this, _, window, cx| this.select_machine(id, window, cx)))
                .child(div().w(px(14.)).flex().justify_center().child(indicator(state.color())))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(e.config.name.clone()))
                        .child(div().truncate().text_size(theme::ui_text_xsmall()).text_color(theme::text_muted()).child(detail)),
                )
                .when(state != State::Off, |d| d.child(div().text_size(theme::ui_text_xsmall()).text_color(state.color()).child(state.label())))
        });

        let empty = self
            .entries
            .is_empty()
            .then(|| div().px_2().py_3().text_size(theme::ui_text_small()).text_color(theme::text_muted()).child("No machines yet. Create one with Ctrl+N."));

        let host_item = |id: &'static str, label: &'static str, name: IconName, tab: Tab| {
            list_item(id, active == Some(tab))
                .on_click(cx.listener(move |this, _, window, cx| this.open(tab, window, cx)))
                .child(div().w(px(14.)).flex().justify_center().child(icon(name, theme::text_muted())))
                .child(label)
        };

        div()
            .id("sidebar")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(248.))
            .h_full()
            .bg(theme::panel())
            .border_r_1()
            .border_color(theme::border())
            .child(panel_header(format!("MACHINES{}", if running > 0 { format!(" · {running} RUNNING") } else { String::new() })).pr_1().child(
                Button::icon_only("sidebar-new", IconName::Plus).compact().on_click(cx.listener(|this, _, window, cx| this.open(Tab::NewMachine, window, cx))),
            ))
            .child(div().id("machine-list").flex_1().min_h_0().overflow_y_scroll().px_1p5().flex().flex_col().gap_px().children(machines).children(empty))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_px()
                    .px_1p5()
                    .pb_1p5()
                    .border_t_1()
                    .border_color(theme::border_variant())
                    .child(panel_header("HOST").px_0p5())
                    .child(host_item("side-host", "Host and hardware", IconName::Server, Tab::Host))
                    .child(host_item("side-welcome", "Welcome", IconName::Home, Tab::Welcome)),
            )
    }
}
