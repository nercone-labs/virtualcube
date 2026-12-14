//! The New machine tab: a name, a system, an installer, and the sizes. Everything else gets
//! the system's defaults, fitted to the host, and can be changed in the settings after.

use super::Workspace;
use crate::ui::{Button, ButtonStyle, IconName, Severity, callout, group_title, muted, segmented, setting, stepper, theme};
use gpui::{Context, div, prelude::*, px};
use vcube_core::config::GuestOs;

impl Workspace {
    pub(super) fn render_new_machine(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let f = &self.form;
        let max_cpus = self.hw.caps.cpus.max(1);
        let max_mem = (self.hw.caps.memory_mib / 1024).max(1);
        let field = |child: gpui::Entity<crate::text_input::TextInput>| div().w(px(340.)).child(child);
        let blockers = self.hw.caps.blockers();
        div().id("new-machine").size_full().overflow_y_scroll().child(
            div()
                .max_w(px(820.))
                .px_6()
                .py_4()
                .flex()
                .flex_col()
                .child(
                    div()
                        .pb_3()
                        .border_b_1()
                        .border_color(theme::border_variant())
                        .child(div().text_size(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).child("New machine"))
                        .child(muted("Pick the system first: it chooses devices its installer has drivers for.")),
                )
                .children(blockers.into_iter().map(|b| callout(Severity::Error, b)))
                .child(group_title("Machine"))
                .child(setting("Name", "", field(f.name.clone())))
                .child(setting(
                    "System",
                    match f.os {
                        GuestOs::Windows => {
                            "UEFI with Secure Boot and TPM 2.0, an NVMe disk and an e1000e network card, which Windows' installer can use without drivers."
                        }
                        GuestOs::Linux => "virtio disk and network, virtio-gpu with 3D and Vulkan, virtio-sound.",
                        GuestOs::Other => "Devices with drivers in most systems: NVMe, e1000e, VGA, Intel HD Audio.",
                    },
                    segmented("os", &[(GuestOs::Linux, "Linux"), (GuestOs::Windows, "Windows"), (GuestOs::Other, "Other")], f.os, true, {
                        let this = cx.entity();
                        move |os, _, cx| {
                            this.update(cx, |this, cx| {
                                this.form.os = os;
                                if os == GuestOs::Windows {
                                    this.form.memory_gib = this.form.memory_gib.max(8);
                                    this.form.disk_gib = this.form.disk_gib.max(128);
                                }
                                cx.notify()
                            })
                        }
                    }),
                ))
                .child(setting(
                    "Installer",
                    "An ISO image to boot from. Optional.",
                    div().flex().gap_1().child(field(f.iso.clone()).w(px(300.))).child(
                        Button::icon_only("iso-browse", IconName::Folder).style(ButtonStyle::Subtle).on_click(cx.listener(|this, _, window, cx| {
                            this.pick_file("Choose an installer image", window, cx, |this, path, cx| {
                                this.form.iso.update(cx, |t, cx| t.set_text(path.display().to_string(), cx));
                            })
                        })),
                    ),
                ))
                .child(group_title("Size"))
                .child(setting(
                    "Virtual CPUs",
                    format!("The host has {max_cpus}."),
                    stepper(
                        "new-cpus",
                        format!("{}", f.vcpus),
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.form.vcpus = this.form.vcpus.saturating_sub(1).max(1);
                            cx.notify()
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.form.vcpus = (this.form.vcpus + 1).min(max_cpus);
                            cx.notify()
                        }),
                    ),
                ))
                .child(setting(
                    "Memory",
                    format!("The host has {} GiB.", max_mem),
                    stepper(
                        "new-mem",
                        format!("{} GiB", f.memory_gib),
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.form.memory_gib = this.form.memory_gib.saturating_sub(1).max(1);
                            cx.notify()
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.form.memory_gib = (this.form.memory_gib + 1).min(max_mem);
                            cx.notify()
                        }),
                    ),
                ))
                .child(setting(
                    "Disk",
                    "A qcow2 image that grows as the guest writes.",
                    stepper(
                        "new-disk",
                        format!("{} GiB", f.disk_gib),
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.form.disk_gib = (this.form.disk_gib / 2).max(8);
                            cx.notify()
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.form.disk_gib = (this.form.disk_gib * 2).min(8192);
                            cx.notify()
                        }),
                    ),
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .pt_4()
                        .child(
                            Button::new("create", "Create machine")
                                .icon(IconName::Plus)
                                .style(ButtonStyle::Filled)
                                .on_click(cx.listener(|this, _, window, cx| this.create_machine(window, cx))),
                        )
                        .child(Button::new("cancel", "Cancel").on_click(cx.listener(|this, _, window, cx| {
                            if let Some(i) = this.tabs.iter().position(|t| *t == super::Tab::NewMachine) {
                                this.close_tab(i, window, cx);
                            }
                        }))),
                ),
        )
    }
}
