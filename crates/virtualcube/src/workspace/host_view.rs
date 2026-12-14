//! The Host tab: what this computer can give machines, and what is missing for the rest.

use super::{Workspace, gib};
use crate::actions::Rescan;
use crate::ui::{Button, IconName, Severity, callout, fact, group_title, icon, muted, theme};
use gpui::{AnyElement, Context, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_host(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let hw = &self.hw;
        let caps = &hw.caps;
        let f = &caps.qemu_features;
        let check = |ok: bool, name: &str, detail: String| -> AnyElement {
            div()
                .flex()
                .items_center()
                .gap_2()
                .py_1()
                .child(icon(if ok { IconName::Check } else { IconName::Warning }, if ok { theme::success() } else { theme::warning() }))
                .child(div().w(px(220.)).flex_none().child(name.to_owned()))
                .child(muted(detail))
                .into_any_element()
        };
        let qemu = caps.qemu.as_ref().map(|(p, v)| format!("{v} at {}", p.display())).unwrap_or_else(|| format!("{} not found", caps.arch.qemu_binary()));
        let mut rows: Vec<AnyElement> = caps.blockers().into_iter().map(|b| callout(Severity::Error, b).into_any_element()).collect();
        rows.extend([
            group_title("Virtualization"),
            check(caps.kvm, "KVM", if caps.kvm { "/dev/kvm is usable".into() } else { "enable virtualization in the firmware; join the kvm group".into() }),
            check(caps.qemu.is_some(), "QEMU", qemu),
            check(caps.iommu, "IOMMU", if caps.iommu { "PCI passthrough can work".into() } else { "boot with intel_iommu=on or amd_iommu=on".into() }),
            check(hw.firmwares > 0, "UEFI firmware", format!("{} build(s) for {}", hw.firmwares, caps.arch.name())),
            check(caps.swtpm.is_some(), "swtpm", "an emulated TPM 2.0".into()),
            group_title("QEMU's optional parts"),
            check(f.vfio_user, "vfio-user", "the CUBE device and the guest agent (QEMU 10.1)".into()),
            check(f.virgl, "virglrenderer", "3D graphics for Linux guests".into()),
            check(f.has_display("egl-headless"), "egl-headless", "3D shown in VirtualCUBE's window".into()),
            check(f.has_display("gtk"), "GTK display", "QEMU's own window".into()),
            check(f.virtio_sound, "virtio-sound", "else Intel HD Audio".into()),
            check(f.aio_io_uring, "io_uring", "the fastest disk I/O".into()),
            check(f.sandbox, "seccomp", "QEMU confined with -sandbox".into()),
            check(
                f.audio_driver(vcube_core::config::AudioBackend::PipeWire) != "none",
                "Audio drivers",
                if f.audio_drivers.is_empty() { "none".into() } else { format!("{} (sound needs PipeWire, PulseAudio or ALSA)", f.audio_drivers.join(", ")) },
            ),
            group_title("Network"),
            check(caps.passt.is_some() && f.netdev_passt, "passt", "fast user networking without privileges".into()),
            check(caps.vhost_net, "vhost-net", "kernel networking for bridges and taps".into()),
            group_title("Resources"),
            fact("Architecture", caps.arch.name()),
            fact("CPUs", caps.cpus.to_string()),
            fact("Memory", gib(caps.memory_mib)),
            fact("Huge pages (2 MiB)", format!("{} free of {}", caps.hugepages.0, caps.hugepages.1)),
            group_title("GPUs"),
        ]);
        if hw.render_nodes.is_empty() {
            rows.push(muted("No GPU render nodes: 3D graphics need one.").into_any_element());
        }
        for n in &hw.render_nodes {
            let name = n.pci.as_ref().and_then(|a| hw.pci.iter().find(|d| d.address.to_string() == *a)).map(|d| d.display_name()).unwrap_or_default();
            rows.push(fact(n.path.display().to_string(), format!("{name} ({})", n.driver)));
        }
        rows.push(group_title("VR"));
        rows.push(match &hw.xr_runtime {
            Some(r) => fact("OpenXR runtime", format!("{} ({})", r.name, r.manifest.display())),
            None => fact("OpenXR runtime", "none active: install Monado, WiVRn, ALVR or SteamVR and make it the active runtime"),
        });
        if hw.vr.is_empty() {
            rows.push(fact("Headsets", "none connected"));
        }
        for d in &hw.vr.usb {
            rows.push(fact(format!("USB {}", d.device.id()), d.label));
        }
        for d in &hw.vr.displays {
            rows.push(fact(
                d.connector.clone(),
                format!("{} on GPU {}", d.name.clone().unwrap_or_else(|| d.manufacturer.clone()), d.gpu.clone().unwrap_or_else(|| "?".into())),
            ));
        }
        rows.push(group_title("Devices"));
        rows.push(fact("PCI devices", hw.pci.len().to_string()));
        rows.push(fact("USB devices", hw.usb.len().to_string()));
        rows.push(fact(
            "Cameras",
            if hw.cameras.is_empty() { "none".into() } else { hw.cameras.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(", ") },
        ));

        div().id("host").size_full().overflow_y_scroll().child(
            div()
                .max_w(px(820.))
                .px_6()
                .py_4()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .pb_3()
                        .border_b_1()
                        .border_color(theme::border_variant())
                        .child(
                            div()
                                .flex_1()
                                .child(div().text_size(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Host"))
                                .child(muted("What this computer gives its machines.")),
                        )
                        .child(
                            Button::new("rescan", "Rescan")
                                .icon(IconName::Restart)
                                .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(Rescan), cx))),
                        ),
                )
                .children(rows),
        )
    }
}
