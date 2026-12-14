//! The library: every machine as a card, with a live preview of those that run.

use super::{Route, State, Workspace, gib, os_name};
use crate::actions::keys;
use crate::i18n::{t, tf};
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Severity, Variant, badge, callout, card, icon, muted};
use gpui::{AnyElement, Context, ExternalPaths, FontWeight, ObjectFit, SharedString, Window, div, img, prelude::*, px};
use vcube_core::config::GuestOs;

impl Workspace {
    pub(super) fn render_library(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let th = p();
        let query = self.library_search.read(cx).text().to_lowercase();
        let ids: Vec<uuid::Uuid> = self
            .entries
            .iter()
            .filter(|e| query.is_empty() || e.config.name.to_lowercase().contains(&query) || os_name(e.config.os).to_lowercase().contains(&query))
            .map(|e| e.config.id)
            .collect();

        let header = div()
            .flex()
            .items_center()
            .gap_4()
            .pb_5()
            .child(div().flex().flex_col().flex_1().child(div().text_size(theme::text_title()).font_weight(FontWeight::BOLD).child(t("Library"))).child(muted(
                match (self.entries.len(), self.running.len()) {
                    (0, _) => t("No machines yet.").to_owned(),
                    (1, 0) => t("1 machine").to_owned(),
                    (n, 0) => tf("{n} machines", &[("n", &n)]),
                    (n, r) => tf("{n} machines, {r} running", &[("n", &n), ("r", &r)]),
                },
            )))
            .when(!self.entries.is_empty(), |d| d.child(div().w(px(260.)).child(self.library_search.clone())))
            .child(
                Button::new("lib-new", t("New machine"))
                    .icon(Icon::Plus)
                    .variant(Variant::Primary)
                    .shortcut(keys::NEW)
                    .tooltip(t("New machine"))
                    .on_click(cx.listener(|this, _, window, cx| this.go(Route::NewMachine, window, cx))),
            );

        let mut body: Vec<AnyElement> = Vec::new();
        if let Some(hw) = &self.hw {
            for b in hw.caps.blockers() {
                body.push(callout(Severity::Error, b).into_any_element());
            }
        }
        if self.entries.is_empty() {
            body.push(self.render_welcome(cx));
        } else if ids.is_empty() {
            body.push(muted(t("No machine matches the search.")).p_4().into_any_element());
        } else {
            let cards: Vec<AnyElement> = ids.iter().map(|&id| self.machine_card(id, cx)).collect();
            body.push(div().flex().flex_wrap().gap_4().children(cards).into_any_element());
        }
        if !self.broken.is_empty() {
            body.push(crate::ui::section_title(t("Machines that cannot be read")));
            for (dir, error) in &self.broken {
                body.push(callout(Severity::Warning, format!("{}: {error}", dir.display())).into_any_element());
            }
        }

        div()
            .id("library")
            .size_full()
            .overflow_y_scroll()
            .bg(th.background)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.drop_paths(paths, window, cx)))
            .child(div().p_8().max_w(px(1400.)).flex().flex_col().child(header).children(body))
            .into_any_element()
    }

    /// A dropped disc image starts a new machine with it.
    pub(super) fn drop_paths(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let iso = paths.paths().iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso")));
        match iso {
            Some(iso) => {
                self.form.iso = Some(iso.clone());
                self.guess_from_iso(cx);
                self.go(Route::NewMachine, window, cx);
            }
            None => {
                self.notify(t("Drop a disc image (.iso) to make a machine from it."), Severity::Info);
                cx.notify();
            }
        }
    }

    fn render_welcome(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let th = p();
        let step = |n: &'static str, title: &'static str, text: &'static str| {
            div()
                .flex()
                .gap_3()
                .child(
                    div()
                        .flex_none()
                        .size(px(26.))
                        .rounded_full()
                        .bg(th.accent_soft)
                        .text_color(th.accent)
                        .font_weight(FontWeight::BOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(n),
                )
                // Shrinkable, so the text wraps inside the card.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().font_weight(FontWeight::MEDIUM).child(title))
                        .child(muted(text).text_size(theme::text_small())),
                )
        };
        card()
            .p_8()
            .gap_6()
            .max_w(px(720.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .size(px(56.))
                            .rounded(theme::radius_large())
                            .bg(th.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(Icon::Logo, th.accent).size(px(30.))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(theme::text_large()).font_weight(FontWeight::SEMIBOLD).child(t("Welcome to VirtualCUBE")))
                            .child(muted(t("Fast virtual machines on KVM, with GPU acceleration, passthrough and a guest agent."))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(step(
                        "1",
                        t("Create a machine"),
                        t("Name it, choose its system and a disc image to install from. You can also drop an .iso onto this window."),
                    ))
                    .child(step("2", t("Install the system"), t("Start it and install as on a real computer. The machine adapts to what this host has.")))
                    .child(step(
                        "3",
                        t("Install the guest tools"),
                        t("From the VirtualCUBE Guest Tools CD in the guest: shared clipboard, a screen that follows the window, and more."),
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("welcome-new", t("Create a machine"))
                            .icon(Icon::Plus)
                            .variant(Variant::Primary)
                            .on_click(cx.listener(|this, _, window, cx| this.go(Route::NewMachine, window, cx))),
                    )
                    .child(
                        Button::new("welcome-host", t("Check this host"))
                            .icon(Icon::Server)
                            .on_click(cx.listener(|this, _, window, cx| this.go(Route::Host, window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn machine_card(&mut self, id: uuid::Uuid, cx: &mut Context<Self>) -> AnyElement {
        let th = p();
        let Some(entry) = self.entry(id) else { return div().into_any_element() };
        let c = &entry.config;
        let state = self.state(id);
        let preview = self.previews.get(&id).cloned().filter(|_| state.is_on());
        let placeholder = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(if theme::is_dark() { gpui::rgb(0x101216).into() } else { th.panel })
            .child(icon(if c.os == GuestOs::Windows { Icon::Grid } else { Icon::Terminal }, th.text_faint).size(px(30.)))
            .when(state.is_on() && self.running.get(&id).is_some_and(|r| r.screen.is_none()), |d| {
                d.child(div().text_size(theme::text_xsmall()).text_color(th.text_faint).child(t("Screen shown outside VirtualCUBE")))
            });
        let screen = div()
            .relative()
            .w_full()
            .h(px(169.))
            .overflow_hidden()
            .rounded_t(theme::radius_large())
            .bg(gpui::black())
            .child(match preview {
                Some(image) => img(image).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                None => placeholder.into_any_element(),
            })
            .child(div().absolute().top_2().left_2().child(badge(state.label(), state.color())));
        let specs = format!("{} · {} vCPU · {}", os_name(c.os), c.cpu.vcpus, gib(c.memory.size_mib));
        let action: AnyElement = match state {
            State::Off => Button::new(SharedString::from(format!("card-start-{id}")), t("Start"))
                .icon(Icon::Play)
                .variant(Variant::Primary)
                .size(crate::ui::Size::Small)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.start(id, window, cx)
                }))
                .into_any_element(),
            s if s.is_on() => Button::new(SharedString::from(format!("card-show-{id}")), t("Open"))
                .icon(Icon::Monitor)
                .size(crate::ui::Size::Small)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_machine(id, window, cx)
                }))
                .into_any_element(),
            _ => div().into_any_element(),
        };
        card()
            .id(SharedString::from(format!("card-{id}")))
            .w(px(300.))
            .overflow_hidden()
            .cursor_pointer()
            .hover(|s| s.border_color(th.accent.opacity(0.6)).shadow_md())
            .on_click(cx.listener(move |this, _, window, cx| this.open_machine(id, window, cx)))
            .child(screen)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(c.name.clone()))
                            .child(div().truncate().text_size(theme::text_small()).text_color(th.text_muted).child(specs)),
                    )
                    .child(action),
            )
            .into_any_element()
    }
}
