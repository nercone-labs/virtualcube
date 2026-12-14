//! The host: whether it can run machines, what its QEMU has, and its hardware.

use super::{Workspace, gib};
use crate::i18n::{t, tf};
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Severity, callout, card, fact, icon, muted, section_title};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};

/// A check: whether the host has something, its name and what it is for.
fn check(ok: bool, name: &str, detail: impl Into<SharedString>) -> AnyElement {
    let th = p();
    div()
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .py(px(9.))
        .border_b_1()
        .border_color(th.border)
        .child(icon(if ok { Icon::Check } else { Icon::Warning }, if ok { th.success } else { th.warning }))
        .child(div().w(px(200.)).flex_none().font_weight(FontWeight::MEDIUM).child(name.to_owned()))
        .child(div().flex_1().min_w_0().text_color(th.text_muted).text_size(theme::text_small()).child(detail.into()))
        .into_any_element()
}

impl Workspace {
    pub(super) fn render_host(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let header = div()
            .flex()
            .items_center()
            .gap_4()
            .pb_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .child(div().text_size(theme::text_title()).font_weight(FontWeight::BOLD).child(t("Host")))
                    .child(muted(t("What this computer gives its machines."))),
            )
            .child(Button::new("rescan", t("Rescan")).icon(Icon::Refresh).shortcut("f5").on_click(cx.listener(|this, _, _, cx| this.rescan(true, cx))));
        let mut rows: Vec<AnyElement> = Vec::new();
        match &self.hw {
            None => rows.push(muted(t("Scanning the host's hardware…")).py_4().into_any_element()),
            Some(hw) => {
                let caps = &hw.caps;
                let f = &caps.qemu_features;
                let qemu = caps
                    .qemu
                    .as_ref()
                    .map(|(p, v)| format!("{v} ({})", p.display()))
                    .unwrap_or_else(|| tf("{binary} was not found", &[("binary", &caps.arch.qemu_binary())]));
                rows.extend(caps.blockers().into_iter().map(|b| callout(Severity::Error, b).into_any_element()));
                rows.push(section_title(t("Virtualization")));
                rows.push(
                    card()
                        .child(check(
                            caps.kvm,
                            "KVM",
                            if caps.kvm { t("/dev/kvm is usable") } else { t("Enable virtualization in the firmware, and join the kvm group.") },
                        ))
                        .child(check(caps.qemu.is_some(), "QEMU", qemu))
                        .child(check(
                            caps.iommu,
                            "IOMMU",
                            if caps.iommu { t("PCI passthrough can work.") } else { t("Boot with intel_iommu=on or amd_iommu=on for PCI passthrough.") },
                        ))
                        .child(check(
                            !hw.firmwares.is_empty(),
                            t("UEFI firmware"),
                            tf("{n} builds for {arch}", &[("n", &hw.firmwares.len()), ("arch", &caps.arch.name())]),
                        ))
                        .child(check(caps.swtpm.is_some(), "swtpm", t("An emulated TPM 2.0, which Windows 11 needs.")))
                        .into_any_element(),
                );
                rows.push(section_title(t("QEMU's optional parts")));
                rows.push(
                    card()
                        .child(check(f.vfio_user, "vfio-user", t("The CUBE device and the guest agent (QEMU 10.1).")))
                        .child(check(f.virgl, "virglrenderer", t("3D graphics for Linux guests.")))
                        .child(check(f.has_display("egl-headless"), "egl-headless", t("3D shown in VirtualCUBE's window.")))
                        .child(check(f.has_display("gtk"), t("GTK display"), t("QEMU's own window.")))
                        .child(check(f.virtio_sound, "virtio-sound", t("Else Intel HD Audio.")))
                        .child(check(f.aio_io_uring, "io_uring", t("The fastest disk I/O.")))
                        .child(check(f.sandbox, "seccomp", t("QEMU confined with -sandbox.")))
                        .child(check(
                            f.audio_driver(vcube_core::config::AudioBackend::PipeWire) != "none",
                            t("Audio drivers"),
                            if f.audio_drivers.is_empty() { t("none").to_owned() } else { f.audio_drivers.join(", ") },
                        ))
                        .into_any_element(),
                );
                rows.push(section_title(t("Network")));
                rows.push(
                    card()
                        .child(check(caps.passt_networking(), "passt", t("Fast user networking without privileges.")))
                        .child(check(caps.vhost_net, "vhost-net", t("Kernel networking for bridges and taps.")))
                        .into_any_element(),
                );
                rows.push(section_title(t("Resources")));
                rows.push(
                    card()
                        .child(fact(t("Architecture"), caps.arch.name()))
                        .child(fact(t("CPUs"), caps.cpus.to_string()))
                        .child(fact(t("Memory"), gib(caps.memory_mib)))
                        .child(fact(t("Huge pages (2 MiB)"), tf("{free} free of {total}", &[("free", &caps.hugepages.0), ("total", &caps.hugepages.1)])))
                        .into_any_element(),
                );
                rows.push(section_title(t("GPUs")));
                let mut gpus = card();
                if hw.render_nodes.is_empty() {
                    gpus = gpus.child(fact(t("Render nodes"), t("None: 3D graphics need one.")));
                }
                for n in &hw.render_nodes {
                    let name = n.pci.as_ref().and_then(|a| hw.pci.iter().find(|d| d.address.to_string() == *a)).map(|d| d.display_name()).unwrap_or_default();
                    gpus = gpus.child(fact(n.path.display().to_string(), format!("{name} ({})", n.driver)));
                }
                rows.push(gpus.into_any_element());
                rows.push(section_title("VR"));
                let mut vr = card().child(match &hw.xr_runtime {
                    Some(r) => fact(t("OpenXR runtime"), format!("{} ({})", r.name, r.manifest.display())),
                    None => fact(t("OpenXR runtime"), t("None active: install Monado, WiVRn, ALVR or SteamVR and make it the active runtime.")),
                });
                if hw.vr.is_empty() {
                    vr = vr.child(fact(t("Headsets"), t("none connected")));
                }
                for d in &hw.vr.usb {
                    vr = vr.child(fact(format!("USB {}", d.device.id()), d.label));
                }
                for d in &hw.vr.displays {
                    vr = vr.child(fact(
                        d.connector.clone(),
                        format!("{} · GPU {}", d.name.clone().unwrap_or_else(|| d.manufacturer.clone()), d.gpu.clone().unwrap_or_else(|| "?".into())),
                    ));
                }
                rows.push(vr.into_any_element());
                rows.push(section_title(t("Devices")));
                rows.push(
                    card()
                        .child(fact(t("PCI devices"), hw.pci.len().to_string()))
                        .child(fact(t("USB devices"), hw.usb.len().to_string()))
                        .child(fact(
                            t("Cameras"),
                            if hw.cameras.is_empty() { t("none").into() } else { hw.cameras.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(", ") },
                        ))
                        .child(fact(
                            t("Guest tools CD"),
                            self.install.tools_iso.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| t("not installed").into()),
                        ))
                        .into_any_element(),
                );
            }
        }
        div().id("host").size_full().overflow_y_scroll().child(div().max_w(px(900.)).p_8().flex().flex_col().child(header).children(rows)).into_any_element()
    }
}
