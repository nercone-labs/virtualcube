//! A machine's page: its name, state and controls above, and one of its panes below: the
//! screen, an overview, or its settings.

use super::overlays::Dialog;
use super::{Pane, State, Workspace, bytes, duration, gib, os_name};
use crate::i18n::{t, tf};
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Severity, Variant, callout, card, fact, icon, muted, section_title};
use cube_protocol::message::gpu_api;
use gpui::{AnyElement, Context, FontWeight, ObjectFit, SharedString, Window, div, img, prelude::*, px};
use uuid::Uuid;
use vcube_core::config::*;

pub fn api_names(apis: u32) -> String {
    let names = [
        (gpu_api::VULKAN, "Vulkan"),
        (gpu_api::OPENGL, "OpenGL"),
        (gpu_api::OPENCL, "OpenCL"),
        (gpu_api::HIP, "HIP"),
        (gpu_api::CUDA, "CUDA"),
        (gpu_api::DIRECT3D11, "Direct3D 11"),
        (gpu_api::DIRECT3D12, "Direct3D 12"),
        (gpu_api::VAAPI, "VA-API"),
    ];
    let list: Vec<&str> = names.iter().filter(|(bit, _)| apis & bit != 0).map(|(_, n)| *n).collect();
    if list.is_empty() { t("none reported").into() } else { list.join(", ") }
}

impl Workspace {
    pub(super) fn render_machine(&mut self, id: Uuid, pane: Pane, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let th = p();
        // The screen fills the page; the tabs stay above it.
        let header = div()
            .flex()
            .flex_none()
            .items_end()
            .gap_4()
            .px_6()
            .pt_2()
            .bg(th.panel)
            .border_b_1()
            .border_color(th.border)
            .child(self.pane_tabs(id, pane, cx))
            .child(div().flex_1())
            .child(div().pb_1().child(self.machine_menu(id, cx)));
        let body = match pane {
            Pane::Screen => match self.running.get(&id).and_then(|r| r.screen.clone()) {
                Some(screen) => div().flex_1().min_h_0().child(screen).into_any_element(),
                None => self.render_overview(id, window, cx),
            },
            Pane::Overview => self.render_overview(id, window, cx),
            Pane::Settings => self.render_settings(id, window, cx),
        };
        div().flex().flex_col().size_full().child(header).child(body).into_any_element()
    }

    /// Less frequent actions of a machine.
    fn machine_menu(&mut self, id: Uuid, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state(id);
        let on = state.is_on();
        let headset = self.running.get(&id).is_some_and(|r| r.headset.is_some());
        div()
            .flex()
            .items_center()
            .gap_1()
            .when(on, |d| {
                d.child(
                    Button::icon_only(SharedString::from(format!("restart-{id}")), Icon::Restart)
                        .size(crate::ui::Size::Small)
                        .tooltip(t("Restart"))
                        .on_click(cx.listener(move |this, _, _, cx| this.control(id, cx, |m| m.reboot().map_err(|e| e.to_string())))),
                )
                .child(
                    Button::icon_only(SharedString::from(format!("headset-{id}")), Icon::Headset)
                        .size(crate::ui::Size::Small)
                        .selected(headset)
                        .tooltip(t("Show in a VR headset"))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_headset(id, cx))),
                )
            })
            .when(!on, |d| {
                d.child(
                    Button::icon_only(SharedString::from(format!("folder-{id}")), Icon::Folder)
                        .size(crate::ui::Size::Small)
                        .tooltip(t("Open its folder"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(e) = this.entry(id) {
                                cx.reveal_path(&e.dir);
                            }
                        })),
                )
            })
            .child(self.power_controls(id, false, cx))
    }

    fn render_overview(&mut self, id: Uuid, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let th = p();
        let Some(entry) = self.entry(id).cloned() else { return div().into_any_element() };
        let c = &entry.config;
        let state = self.state(id);
        let mut rows: Vec<AnyElement> = Vec::new();

        // The machine at a glance, with its screen when it runs.
        let preview = self.previews.get(&id).cloned().filter(|_| state.is_on());
        let hero = card()
            .flex_row()
            .overflow_hidden()
            .child(
                div()
                    .id("overview-preview")
                    .w(px(400.))
                    .h(px(225.))
                    .flex_none()
                    .bg(gpui::black())
                    .when(state.is_on(), |d| {
                        d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| this.go(super::Route::Machine(id, Pane::Screen), window, cx)))
                    })
                    .child(match preview {
                        Some(image) => img(image).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                        None => {
                            div().size_full().flex().items_center().justify_center().child(icon(Icon::Monitor, th.text_faint).size(px(36.))).into_any_element()
                        }
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .p_6()
                    .child(div().text_size(theme::text_title()).font_weight(FontWeight::BOLD).truncate().child(c.name.clone()))
                    .child(muted(format!("{} · {} vCPU · {} · {}", os_name(c.os), c.cpu.vcpus, gib(c.memory.size_mib), state.label())))
                    .child(div().flex_1())
                    .child(self.usage_row(id, cx)),
            );
        rows.push(hero.into_any_element());

        if let Some(r) = self.running.get(&id) {
            for n in &r.machine.notices {
                rows.push(callout(Severity::Warning, n.clone()).into_any_element());
            }
            rows.push(section_title(t("Guest")));
            let g = r.machine.guest.lock().clone();
            let mut facts = card();
            if g.connected {
                facts = facts
                    .child(fact(t("Guest agent"), if g.software.is_empty() { t("connected").to_owned() } else { g.software.clone() }))
                    .child(fact(
                        t("System"),
                        match (g.os_name.is_empty(), g.kernel.is_empty()) {
                            (true, _) => t("unknown").to_owned(),
                            (false, true) => g.os_name.clone(),
                            (false, false) => format!("{} ({})", g.os_name, g.kernel),
                        },
                    ))
                    .child(fact(t("Host name"), if g.hostname.is_empty() { t("unknown").to_owned() } else { g.hostname.clone() }))
                    .child(fact(t("Addresses"), if g.addresses.is_empty() { t("none").into() } else { g.addresses.replace(',', ", ") }))
                    .child(fact(t("GPU"), if g.gpu_renderer.is_empty() { t("unknown").into() } else { g.gpu_renderer.clone() }))
                    .child(fact(t("GPU APIs"), api_names(g.gpu_apis)))
                    .child(fact(
                        t("Session"),
                        match (g.logged_in, g.locked) {
                            (false, _) => t("nobody signed in"),
                            (true, true) => t("locked"),
                            (true, false) => t("signed in"),
                        },
                    ));
                rows.push(facts.into_any_element());
            } else if r.machine.cube.is_some() {
                rows.push(
                    callout(Severity::Info, t("The guest agent has not connected yet. Install it from the VirtualCUBE Guest Tools CD in the guest for a shared clipboard, a screen that follows the window, and clean shutdowns."))
                        .into_any_element(),
                );
            } else {
                rows.push(callout(Severity::Info, t("The CUBE device is off for this run, so there is no guest agent.")).into_any_element());
            }
        }

        rows.push(section_title(t("Machine")));
        rows.push(
            card()
                .child(fact(t("System"), os_name(c.os)))
                .child(fact(
                    t("Processor"),
                    tf("{n} virtual CPUs ({model}), {threads} per core", &[("n", &c.cpu.vcpus), ("model", &c.cpu.model), ("threads", &c.cpu.threads)]),
                ))
                .child(fact(t("Memory"), gib(c.memory.size_mib)))
                .child(fact(
                    t("Graphics"),
                    match c.gpu.mode {
                        GpuMode::Basic => t("Basic").to_owned(),
                        GpuMode::Virtio3d => if c.gpu.venus { t("3D with Vulkan") } else { t("3D") }.to_owned(),
                        GpuMode::Passthrough => t("A host GPU").to_owned(),
                    },
                ))
                .child(fact(
                    t("Firmware"),
                    match (c.firmware.kind, c.firmware.secure_boot, c.firmware.tpm) {
                        (FirmwareKind::Bios, _, tpm) => format!("BIOS{}", if tpm { ", TPM 2.0" } else { "" }),
                        (FirmwareKind::Uefi, sb, tpm) => format!("UEFI{}{}", if sb { ", Secure Boot" } else { "" }, if tpm { ", TPM 2.0" } else { "" }),
                    },
                ))
                .child(fact(
                    t("Disks"),
                    if c.disks.is_empty() { t("none").into() } else { c.disks.iter().map(|d| d.path.display().to_string()).collect::<Vec<_>>().join(", ") },
                ))
                .child(fact(
                    t("Disc images"),
                    if c.cdroms.is_empty() { t("none").into() } else { c.cdroms.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ") },
                ))
                .child(fact(t("Folder"), entry.dir.display().to_string()))
                .child(fact("ID", c.id.to_string()))
                .into_any_element(),
        );

        if state == State::Off {
            rows.push(section_title(t("Danger zone")));
            rows.push(
                card()
                    .child(crate::ui::setting_row(
                        t("Delete this machine"),
                        t("Removes its folder: the configuration, its disks, UEFI variables and TPM state."),
                        Button::new(SharedString::from(format!("delete-{id}")), if self.is_deleting(id) { t("Deleting…") } else { t("Delete…") })
                            .icon(Icon::Trash)
                            .variant(Variant::Danger)
                            .disabled(self.is_deleting(id))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.dialog = Some(Dialog::Delete(id));
                                cx.notify();
                            })),
                    ))
                    .into_any_element(),
            );
        }

        div()
            .id(SharedString::from(format!("overview-{id}")))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(div().max_w(px(980.)).p_8().flex().flex_col().children(rows))
            .into_any_element()
    }

    fn usage_row(&self, id: Uuid, _cx: &mut Context<Self>) -> AnyElement {
        let th = p();
        let Some(r) = self.running.get(&id) else {
            return muted(t("Not running.")).into_any_element();
        };
        let stat = |ic: Icon, label: &'static str, value: String| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().size(px(32.)).rounded(theme::radius()).bg(th.element).flex().items_center().justify_center().child(icon(ic, th.text_muted)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().text_size(theme::text_xsmall()).text_color(th.text_faint).child(label))
                        .child(div().font_weight(FontWeight::MEDIUM).child(value)),
                )
        };
        let vcpus = r.machine.entry.config.cpu.vcpus.max(1) as f32;
        div()
            .flex()
            .flex_wrap()
            .gap_6()
            .child(stat(Icon::Cpu, t("Processor"), format!("{:.0}%", (r.usage.cpu / vcpus * 100.0).min(100.0))))
            .child(stat(Icon::Memory, t("Memory in use"), bytes(r.usage.memory)))
            .child(stat(Icon::Activity, t("Running for"), duration(r.machine.started().elapsed())))
            .into_any_element()
    }
}
