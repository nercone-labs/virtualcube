//! Making a machine: a name, a system, a disc image to install from, and its size. Everything
//! else starts at defaults that suit the system, fitted to what this host has.

use super::{Pane, Route, Workspace, gib};
use crate::i18n::{t, tf};
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Severity, Size, Variant, callout, card, icon, muted, segmented, setting_row, stepper};
use gpui::{AnyElement, Context, ExternalPaths, Focusable, FontWeight, SharedString, Window, div, prelude::*, px};
use vcube_core::config::*;

impl Workspace {
    /// Guesses the system and a name from the disc image's file name.
    pub(super) fn guess_from_iso(&mut self, cx: &mut Context<Self>) {
        let Some(iso) = &self.form.iso else { return };
        let stem = iso.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let lower = stem.to_lowercase();
        if lower.starts_with("win") || lower.contains("windows") {
            self.form.os = GuestOs::Windows;
            self.form.disk_gib = self.form.disk_gib.max(80);
        } else if ["fedora", "ubuntu", "debian", "arch", "opensuse", "mint", "manjaro", "nixos", "alma", "rocky", "centos", "pop", "kali", "linux"]
            .iter()
            .any(|d| lower.contains(d))
        {
            self.form.os = GuestOs::Linux;
        }
        if self.form.name.read(cx).text().trim().is_empty() {
            let name: String = stem.split(['-', '_', '.']).take(2).collect::<Vec<_>>().join(" ");
            self.form.name.update(cx, |input, cx| input.set_text(name, cx));
        }
    }

    pub(super) fn render_new_machine(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let th = p();
        let (max_cpus, max_mem) = self.hw.as_ref().map(|h| (h.caps.cpus.max(1), (h.caps.memory_mib / 1024).max(1))).unwrap_or((64, 512));
        let f = &self.form;
        let os_options = [(GuestOs::Linux, SharedString::from("Linux")), (GuestOs::Windows, "Windows".into()), (GuestOs::Other, t("Other").into())];
        let this = cx.entity();
        let iso_label: SharedString = match &f.iso {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into(),
            None => t("None: install later, or boot from the network").into(),
        };
        let note = match f.os {
            GuestOs::Windows => {
                t("Windows gets UEFI with Secure Boot, a TPM, an NVMe disk and an Intel network card, which its installer can use without extra drivers.")
            }
            GuestOs::Linux => t("Linux gets virtio devices and 3D graphics, the fastest there are."),
            GuestOs::Other => t("Other systems get devices with drivers almost everywhere."),
        };
        let form = card()
            .overflow_hidden()
            .child(setting_row(t("Name"), t("Shown in the library."), div().w(px(300.)).child(f.name.clone())))
            .child(setting_row(
                t("System"),
                note,
                segmented("new-os", &os_options, f.os, true, {
                    let this = this.clone();
                    move |os, _, cx| {
                        this.update(cx, |this, cx| {
                            this.form.os = os;
                            cx.notify()
                        })
                    }
                }),
            ))
            .child(setting_row(
                t("Install from"),
                iso_label,
                div()
                    .flex()
                    .gap_2()
                    .when(f.iso.is_some(), |d| {
                        d.child(Button::icon_only("new-iso-clear", Icon::Close).size(Size::Small).tooltip(t("Remove")).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.form.iso = None;
                                cx.notify();
                            },
                        )))
                    })
                    .child(Button::new("new-iso", t("Choose a disc image…")).icon(Icon::Disc).on_click(cx.listener(|this, _, window, cx| {
                        this.pick_file(t("Choose a disc image to install from"), window, cx, |this, path, cx| {
                            this.form.iso = Some(path);
                            this.guess_from_iso(cx);
                            cx.notify();
                        })
                    }))),
            ))
            .child(setting_row(
                t("Virtual CPUs"),
                tf("The host has {n}.", &[("n", &max_cpus)]),
                stepper(
                    "new-cpus",
                    format!("{}", f.vcpus),
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.form.vcpus = this.form.vcpus.saturating_sub(1).max(1);
                        cx.notify();
                    }),
                    cx.listener(move |this, _, _, cx| {
                        this.form.vcpus = (this.form.vcpus + 1).min(max_cpus);
                        cx.notify();
                    }),
                ),
            ))
            .child(setting_row(
                t("Memory"),
                tf("The host has {mem}.", &[("mem", &gib(max_mem * 1024))]),
                stepper(
                    "new-mem",
                    gib(f.memory_gib * 1024),
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.form.memory_gib = this.form.memory_gib.saturating_sub(1).max(1);
                        cx.notify();
                    }),
                    cx.listener(move |this, _, _, cx| {
                        this.form.memory_gib = (this.form.memory_gib + 1).min(max_mem);
                        cx.notify();
                    }),
                ),
            ))
            .child(setting_row(
                t("Disk"),
                t("Grows as the guest writes to it; this is the most it can hold."),
                stepper(
                    "new-disk",
                    format!("{} GiB", f.disk_gib),
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.form.disk_gib = if this.form.disk_gib > 64 { this.form.disk_gib - 32 } else { this.form.disk_gib.saturating_sub(8).max(8) };
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.form.disk_gib = if this.form.disk_gib >= 64 { (this.form.disk_gib + 32).min(16384) } else { this.form.disk_gib + 8 };
                        cx.notify();
                    }),
                ),
            ));

        let mut notes: Vec<AnyElement> = Vec::new();
        if f.memory_gib * 1024 > self.hw.as_ref().map(|h| h.caps.memory_mib * 3 / 4).unwrap_or(u64::MAX) {
            notes.push(callout(Severity::Warning, t("This is more than three quarters of the host's memory: the host may start swapping.")).into_any_element());
        }
        if let Some(hw) = &self.hw {
            for b in hw.caps.blockers() {
                notes.push(callout(Severity::Error, b).into_any_element());
            }
        }

        div()
            .id("new-machine")
            .size_full()
            .overflow_y_scroll()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.drop_paths(paths, window, cx)))
            .child(
                div()
                    .max_w(px(820.))
                    .p_8()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(40.))
                                    .rounded(theme::radius_large())
                                    .bg(th.accent_soft)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon(Icon::Plus, th.accent)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(theme::text_title()).font_weight(FontWeight::BOLD).child(t("New machine")))
                                    .child(muted(t("Everything here can be changed later in the machine's settings."))),
                            ),
                    )
                    .child(form)
                    .children(notes)
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(Button::new("new-cancel", t("Cancel")).on_click(cx.listener(|this, _, window, cx| this.back(window, cx))))
                            .child(
                                Button::new("new-create", if f.creating { t("Creating…") } else { t("Create") })
                                    .icon(Icon::Check)
                                    .variant(Variant::Primary)
                                    .disabled(f.creating)
                                    .on_click(cx.listener(|this, _, window, cx| this.create_machine(window, cx))),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn create_machine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.creating {
            return;
        }
        let name = self.form.name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            self.notify(t("Give the machine a name."), Severity::Warning);
            let focus = self.form.name.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
            return;
        }
        let f = &self.form;
        let mut config = VmConfig::new(&name, f.os);
        config.cpu.vcpus = f.vcpus;
        config.memory.size_mib = f.memory_gib * 1024;
        config.disks.push(Disk {
            path: "disk0.qcow2".into(),
            format: DiskFormat::Qcow2,
            bus: if f.os == GuestOs::Linux { DiskBus::Virtio } else { DiskBus::Nvme },
            cache: DiskCache::None,
            discard: true,
            readonly: false,
            queues: 0,
        });
        if let Some(iso) = &f.iso {
            config.cdroms.push(iso.clone());
        }
        // Saved as the host can run it, so the settings show what the machine will get.
        if let Some(hw) = &self.hw {
            let view = vcube_core::adapt::HostView { caps: &hw.caps, firmwares: &hw.firmwares, render_node: !hw.render_nodes.is_empty(), usb: &[] };
            let adapted = vcube_core::adapt::adapt(&config, &view);
            config = adapted.config;
            for n in adapted.notices {
                self.notify(n, Severity::Info);
            }
        }
        let dir = match self.store.save(&config) {
            Ok(d) => d,
            Err(e) => {
                self.notify(e.to_string(), Severity::Error);
                cx.notify();
                return;
            }
        };
        self.form.creating = true;
        let disk_gib = self.form.disk_gib;
        let id = config.id;
        cx.spawn_in(window, async move |this, cx| {
            let result =
                cx.background_executor().spawn(async move { vcube_vmm::machine::create_disk(&dir.join("disk0.qcow2"), disk_gib, DiskFormat::Qcow2) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.form.creating = false;
                this.reload();
                match result {
                    Ok(()) => this.notify(tf("Created {name}.", &[("name", &name)]), Severity::Success),
                    Err(e) => this.notify(tf("The machine was created, but its disk was not: {error}", &[("error", &e)]), Severity::Error),
                }
                this.form.name.update(cx, |input, cx| input.set_text("", cx));
                this.form.iso = None;
                this.history.retain(|r| *r != Route::NewMachine);
                // Show the new machine, unless the user went elsewhere meanwhile.
                if this.route == Route::NewMachine {
                    this.route = Route::Library;
                    this.go(Route::Machine(id, Pane::Overview), window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
