//! A machine's settings, laid out like Zed's settings editor: categories on the left, one
//! setting a row on the right, each with what it does. Settings change while the machine is
//! off; USB devices also while it runs.

use super::{State, Tab, Workspace, gib, os_name};
use crate::ui::{
    Button, ButtonStyle, IconName, Severity, callout, fact, group_title, icon, indicator, list_item, muted, segmented, setting, stepper, switch, theme,
};
use cube_protocol::message::gpu_api;
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use std::path::PathBuf;
use uuid::Uuid;
use vcube_core::config::*;
use vcube_core::host::vr::VrRole;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsPage {
    #[default]
    Overview,
    Processor,
    Graphics,
    Storage,
    Network,
    Devices,
    Passthrough,
    Agent,
    Vr,
}

const PAGES: &[(SettingsPage, IconName, &str)] = &[
    (SettingsPage::Overview, IconName::Info, "Overview"),
    (SettingsPage::Processor, IconName::Cpu, "Processor and memory"),
    (SettingsPage::Graphics, IconName::Monitor, "Graphics and display"),
    (SettingsPage::Storage, IconName::Disk, "Storage"),
    (SettingsPage::Network, IconName::Network, "Network"),
    (SettingsPage::Devices, IconName::Sound, "Devices and firmware"),
    (SettingsPage::Passthrough, IconName::Usb, "Passthrough"),
    (SettingsPage::Agent, IconName::Cube, "Guest agent (CUBE)"),
    (SettingsPage::Vr, IconName::Headset, "VR"),
];

fn api_names(apis: u32) -> String {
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
    if list.is_empty() { "none reported".into() } else { list.join(", ") }
}

/// What a callback that changes the configuration looks like.
type Edit = fn(&mut VmConfig);

impl Workspace {
    pub(super) fn render_settings(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.entry(id).cloned() else {
            return div().p_4().child(muted("This machine was removed.")).into_any_element();
        };
        let page = self.settings_page.get(&id).copied().unwrap_or_default();
        let state = self.state(id);
        let editable = state == State::Off;
        let c = &entry.config;

        let nav = div().flex().flex_col().gap_px().w(px(210.)).flex_none().p_2().border_r_1().border_color(theme::border_variant()).children(PAGES.iter().map(
            |&(p, name, label)| {
                list_item(SharedString::from(format!("page-{label}")), p == page)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_page.insert(id, p);
                        this.confirm_delete = None;
                        cx.notify();
                    }))
                    .child(icon(name, if p == page { theme::text() } else { theme::text_muted() }))
                    .child(label)
            },
        ));

        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .pb_3()
            .border_b_1()
            .border_color(theme::border_variant())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).truncate().child(c.name.clone()))
                    .child(div().flex().items_center().gap_1p5().child(indicator(state.color())).child(muted(format!(
                        "{} · {} · {} vCPU · {}",
                        state.label(),
                        os_name(c.os),
                        c.cpu.vcpus,
                        gib(c.memory.size_mib)
                    )))),
            )
            .child(match state {
                State::Off => Button::new("settings-start", "Start")
                    .icon(IconName::Play)
                    .style(ButtonStyle::Filled)
                    .key_hint("ctrl-enter")
                    .on_click(cx.listener(move |this, _, window, cx| this.start(id, window, cx)))
                    .into_any_element(),
                State::Starting => Button::new("settings-starting", "Starting…").disabled(true).into_any_element(),
                _ => Button::new("settings-screen", "Show screen")
                    .icon(IconName::Monitor)
                    .on_click(cx.listener(move |this, _, window, cx| this.open(Tab::Screen(id), window, cx)))
                    .into_any_element(),
            });

        let mut rows: Vec<AnyElement> = Vec::new();
        if !editable && page != SettingsPage::Overview {
            rows.push(
                callout(Severity::Info, "These settings can be changed while the machine is off. USB devices can be plugged in and out while it runs.")
                    .into_any_element(),
            );
        }
        rows.extend(match page {
            SettingsPage::Overview => self.page_overview(id, &entry, window, cx),
            SettingsPage::Processor => self.page_processor(id, c, editable, cx),
            SettingsPage::Graphics => self.page_graphics(id, c, editable, cx),
            SettingsPage::Storage => self.page_storage(id, c, editable, window, cx),
            SettingsPage::Network => self.page_network(id, c, editable, cx),
            SettingsPage::Devices => self.page_devices(id, c, editable, cx),
            SettingsPage::Passthrough => self.page_passthrough(id, c, editable, cx),
            SettingsPage::Agent => self.page_agent(id, c, editable, cx),
            SettingsPage::Vr => self.page_vr(id, c, editable, cx),
        });

        div()
            .size_full()
            .flex()
            .child(nav)
            .child(
                div()
                    .id(SharedString::from(format!("settings-{id}")))
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(div().max_w(px(820.)).px_6().py_4().flex().flex_col().child(header).children(rows)),
            )
            .into_any_element()
    }

    /// A switch bound to a boolean of the configuration.
    fn toggle(&self, id: Uuid, key: &str, on: bool, enabled: bool, flip: Edit, cx: &mut Context<Self>) -> impl IntoElement {
        switch(SharedString::from(format!("{key}-{id}")), on, enabled, cx.listener(move |this, _, _, cx| this.edit(id, cx, flip)))
    }

    fn page_overview(&mut self, id: Uuid, entry: &vcube_core::store::Entry, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = &entry.config;
        let mut out = Vec::new();
        if let Some(r) = self.running.get(&id) {
            out.push(group_title("Guest"));
            let g = r.machine.guest.lock().clone();
            if g.connected {
                out.push(fact("Agent", if g.software.is_empty() { "connected".to_owned() } else { g.software.clone() }));
                out.push(fact("System", format!("{} ({})", g.os_name, g.kernel)));
                out.push(fact("Host name", g.hostname.clone()));
                out.push(fact("Addresses", if g.addresses.is_empty() { "none".into() } else { g.addresses.replace(',', ", ") }));
                out.push(fact("GPU", if g.gpu_renderer.is_empty() { "unknown".into() } else { g.gpu_renderer.clone() }));
                out.push(fact("GPU APIs", api_names(g.gpu_apis)));
            } else if r.machine.entry.config.cube.enabled {
                out.push(
                    callout(Severity::Info, "The guest agent has not connected yet. Install it from the VirtualCUBE Guest Tools CD in the guest.")
                        .into_any_element(),
                );
            } else {
                out.push(callout(Severity::Info, "The CUBE device is off for this run, so there is no guest agent.").into_any_element());
            }
            out.push(fact("Running for", {
                let s = r.started.elapsed().as_secs();
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            }));
        }
        out.push(group_title("Machine"));
        out.push(fact("System", os_name(c.os)));
        out.push(fact("Processor", format!("{} virtual CPUs ({}), {} thread(s) per core", c.cpu.vcpus, c.cpu.model, c.cpu.threads)));
        out.push(fact("Memory", gib(c.memory.size_mib)));
        out.push(fact(
            "Graphics",
            match c.gpu.mode {
                GpuMode::Basic => "Basic".to_owned(),
                GpuMode::Virtio3d => format!("3D (virtio-gpu){}", if c.gpu.venus { " with Vulkan" } else { "" }),
                GpuMode::Passthrough => "Passed-through GPU".to_owned(),
            },
        ));
        out.push(fact(
            "Firmware",
            match (c.firmware.kind, c.firmware.secure_boot, c.firmware.tpm) {
                (FirmwareKind::Bios, _, tpm) => format!("BIOS{}", if tpm { ", TPM 2.0" } else { "" }),
                (FirmwareKind::Uefi, sb, tpm) => format!("UEFI{}{}", if sb { ", Secure Boot" } else { "" }, if tpm { ", TPM 2.0" } else { "" }),
            },
        ));
        out.push(fact("Disks", c.disks.iter().map(|d| d.path.display().to_string()).collect::<Vec<_>>().join(", ")));
        out.push(fact("Folder", entry.dir.display().to_string()));
        out.push(fact("ID", c.id.to_string()));

        if self.state(id) == State::Off {
            out.push(group_title("Danger zone"));
            let confirming = self.confirm_delete == Some(id);
            out.push(setting(
                "Delete this machine",
                "Removes its folder: the configuration, its disks, UEFI variables and TPM state. CD images elsewhere are kept.",
                Button::new(SharedString::from(format!("delete-{id}")), if confirming { "Click again to delete" } else { "Delete…" })
                    .icon(IconName::Trash)
                    .style(ButtonStyle::Danger)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.confirm_delete == Some(id) {
                            this.delete(id, window, cx);
                        } else {
                            this.confirm_delete = Some(id);
                            cx.notify();
                        }
                    })),
            ));
        }
        out
    }

    fn page_processor(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let max_cpus = self.hw.caps.cpus.max(1);
        let max_mem = (self.hw.caps.memory_mib / 1024).max(1);
        vec![
            group_title("Processor"),
            setting(
                "Virtual CPUs",
                format!("The host has {max_cpus}."),
                stepper(
                    "cpus",
                    format!("{}", c.cpu.vcpus),
                    editable,
                    cx.listener(move |this, _, _, cx| {
                        this.edit(id, cx, |c| {
                            c.cpu.vcpus = (c.cpu.vcpus.saturating_sub(c.cpu.threads)).max(c.cpu.threads);
                            c.cpu.pin.clear();
                        })
                    }),
                    cx.listener(move |this, _, _, cx| {
                        this.edit(id, cx, |c| {
                            c.cpu.vcpus = (c.cpu.vcpus + c.cpu.threads).min(max_cpus);
                            c.cpu.pin.clear();
                        })
                    }),
                ),
            ),
            setting(
                "Threads per core",
                "Two present SMT siblings to the guest, which matches host cores pinned in pairs.",
                segmented("threads", &[(1u32, "1"), (2, "2")], c.cpu.threads, editable, {
                    let this = cx.entity();
                    move |t, _, cx| {
                        this.update(cx, |this, cx| {
                            this.edit(id, cx, move |c| {
                                c.cpu.threads = t;
                                c.cpu.vcpus = c.cpu.vcpus.div_ceil(t) * t;
                                c.cpu.pin.clear();
                            })
                        })
                    }
                }),
            ),
            setting(
                "Pin virtual CPUs",
                "Each virtual CPU runs on its own host CPU (the last ones, leaving the first to the host): steadier latency for games and audio.",
                switch(
                    SharedString::from(format!("pin-{id}")),
                    !c.cpu.pin.is_empty(),
                    editable,
                    cx.listener(move |this, _, _, cx| {
                        this.edit(id, cx, |c| {
                            if c.cpu.pin.is_empty() {
                                let first = max_cpus.saturating_sub(c.cpu.vcpus);
                                c.cpu.pin = (first..first + c.cpu.vcpus).collect();
                            } else {
                                c.cpu.pin.clear();
                            }
                        })
                    }),
                ),
            ),
            group_title("Memory"),
            setting(
                "Memory",
                format!("The host has {}.", gib(self.hw.caps.memory_mib)),
                stepper(
                    "mem",
                    gib(c.memory.size_mib),
                    editable,
                    cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.memory.size_mib = (c.memory.size_mib / 1024).saturating_sub(1).max(1) * 1024)),
                    cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.memory.size_mib = ((c.memory.size_mib / 1024) + 1).min(max_mem) * 1024)),
                ),
            ),
            setting(
                "Huge pages",
                format!(
                    "Back memory with 2 MiB pages: fewer TLB misses. Reserve them first; {} of {} are free.",
                    self.hw.caps.hugepages.0, self.hw.caps.hugepages.1
                ),
                self.toggle(id, "hugepages", c.memory.hugepages, editable, |c| c.memory.hugepages = !c.memory.hugepages, cx),
            ),
            setting(
                "Allocate all memory at start",
                "The guest never waits for the host to fault a page in. Always on with PCI passthrough.",
                self.toggle(id, "prealloc", c.memory.prealloc, editable, |c| c.memory.prealloc = !c.memory.prealloc, cx),
            ),
            setting(
                "Memory balloon",
                "Lets the host take back memory the guest does not use. Off with PCI passthrough.",
                self.toggle(id, "balloon", c.memory.balloon, editable, |c| c.memory.balloon = !c.memory.balloon, cx),
            ),
        ]
    }

    fn page_graphics(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.hw.caps.qemu_features;
        let mut out = vec![
            group_title("GPU"),
            setting(
                "GPU",
                match c.gpu.mode {
                    GpuMode::Basic => "A plain framebuffer every guest can drive.",
                    GpuMode::Virtio3d => {
                        "The host GPU renders for the guest through virglrenderer: OpenGL, Vulkan (Venus) and OpenCL (Rusticl) in Linux guests."
                    }
                    GpuMode::Passthrough => {
                        "A host GPU (or an SR-IOV virtual function) on the Passthrough page becomes the guest's own, with every API of its driver: Direct3D, Vulkan, OpenCL, HIP, CUDA."
                    }
                },
                segmented("gpu", &[(GpuMode::Basic, "Basic"), (GpuMode::Virtio3d, "3D"), (GpuMode::Passthrough, "Passthrough")], c.gpu.mode, editable, {
                    let this = cx.entity();
                    move |mode, _, cx| this.update(cx, |this, cx| this.edit(id, cx, move |c| c.gpu.mode = mode))
                }),
            ),
            setting(
                "Vulkan (Venus)",
                "Vulkan for the guest, on which Mesa also offers OpenGL (Zink) and OpenCL (Rusticl). Needs QEMU 9.2 and Mesa's venus driver in the guest.",
                self.toggle(id, "venus", c.gpu.venus, editable && c.gpu.mode == GpuMode::Virtio3d, |c| c.gpu.venus = !c.gpu.venus, cx),
            ),
        ];
        if c.gpu.mode == GpuMode::Virtio3d && !f.virgl {
            out.push(callout(Severity::Warning, "This QEMU was built without virglrenderer: the machine will start with the Basic GPU.").into_any_element());
        }
        if c.gpu.mode == GpuMode::Passthrough && c.passthrough.pci.is_empty() {
            out.push(callout(Severity::Warning, "Choose the GPU on the Passthrough page.").into_any_element());
        }
        out.push(group_title("Screen"));
        out.push(setting(
            "Where the screen is shown",
            match c.display.mode {
                DisplayMode::Integrated => "In this window, in the machine's Screen tab.",
                DisplayMode::Window => "In QEMU's own window, which shows 3D output without a copy.",
                DisplayMode::None => "Nowhere: servers, or a passed-through GPU with its own monitor.",
            },
            segmented(
                "display",
                &[(DisplayMode::Integrated, "Here"), (DisplayMode::Window, "QEMU window"), (DisplayMode::None, "None")],
                c.display.mode,
                editable,
                {
                    let this = cx.entity();
                    move |mode, _, cx| this.update(cx, |this, cx| this.edit(id, cx, move |c| c.display.mode = mode))
                },
            ),
        ));
        out.push(setting(
            "Starting resolution",
            "With the guest agent, the screen then follows the window.",
            segmented(
                "res",
                &[((1280u32, 720u32), "720p"), ((1920, 1080), "1080p"), ((2560, 1440), "1440p"), ((3840, 2160), "4K")],
                (c.display.width, c.display.height),
                editable,
                {
                    let this = cx.entity();
                    move |(w, h), _, cx| {
                        this.update(cx, |this, cx| {
                            this.edit(id, cx, move |c| {
                                c.display.width = w;
                                c.display.height = h;
                            })
                        })
                    }
                },
            ),
        ));
        out
    }

    fn page_storage(&mut self, id: Uuid, c: &VmConfig, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let _ = window;
        let mut out = vec![group_title("Disks")];
        for (i, d) in c.disks.iter().enumerate() {
            out.push(setting(
                d.path.display().to_string(),
                format!("{}, cache {:?}{}", d.format.as_str(), d.cache, if d.discard { ", discards pass through" } else { "" }).to_lowercase(),
                segmented(&format!("bus-{i}"), &[(DiskBus::Virtio, "virtio"), (DiskBus::Nvme, "NVMe"), (DiskBus::Sata, "SATA")], d.bus, editable, {
                    let this = cx.entity();
                    move |bus, _, cx| {
                        this.update(cx, |this, cx| {
                            this.edit(id, cx, move |c| {
                                if let Some(d) = c.disks.get_mut(i) {
                                    d.bus = bus;
                                }
                            })
                        })
                    }
                }),
            ));
        }
        if c.disks.is_empty() {
            out.push(muted("No disks.").py_2().into_any_element());
        }
        out.push(
            muted("virtio is the fastest; Windows needs its drivers first. NVMe works with every Windows installer. SATA works with everything.")
                .pt_1()
                .into_any_element(),
        );
        out.push(group_title("CD and DVD images"));
        for (i, p) in c.cdroms.iter().enumerate() {
            out.push(setting(
                p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()),
                p.display().to_string(),
                Button::new(SharedString::from(format!("cd-remove-{i}")), "Remove").disabled(!editable).on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(id, cx, move |c| {
                        if i < c.cdroms.len() {
                            c.cdroms.remove(i);
                        }
                    })
                })),
            ));
        }
        out.push(
            div()
                .pt_2()
                .child(Button::new("cd-add", "Attach an image…").icon(IconName::Folder).disabled(!editable).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.pick_file("Attach a CD or DVD image", window, cx, move |this, path, cx| this.edit(id, cx, move |c| c.cdroms.push(path)));
                    },
                )))
                .into_any_element(),
        );
        out
    }

    fn page_network(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(nic) = c.network.first() else {
            return vec![group_title("Network"), muted("This machine has no network card.").into_any_element()];
        };
        let passt = self.hw.caps.passt.is_some() && self.hw.caps.qemu_features.netdev_passt;
        vec![
            group_title("Network card"),
            setting(
                "Connection",
                match nic.mode {
                    NetMode::User if passt => "NAT through passt: no privileges, the host's addresses, 64 KiB frames.",
                    NetMode::User => "NAT through QEMU's slirp (install passt for more speed).",
                    NetMode::Bridge { .. } => "On the host's bridge virbr0, through qemu-bridge-helper: the guest is on the LAN.",
                    NetMode::Tap { .. } => "An existing tap device, with vhost-net.",
                },
                segmented(
                    "net",
                    &[(0u8, "NAT"), (1, "Bridge virbr0")],
                    match nic.mode {
                        NetMode::Bridge { .. } => 1,
                        _ => 0,
                    },
                    editable,
                    {
                        let this = cx.entity();
                        move |v, _, cx| {
                            this.update(cx, |this, cx| {
                                this.edit(id, cx, move |c| {
                                    if let Some(n) = c.network.first_mut() {
                                        n.mode = if v == 1 { NetMode::Bridge { bridge: "virbr0".into() } } else { NetMode::User };
                                    }
                                })
                            })
                        }
                    },
                ),
            ),
            setting(
                "Model",
                "virtio-net is the fastest; Intel e1000e has a driver in every Windows installer.",
                segmented("nic", &[(NicModel::Virtio, "virtio-net"), (NicModel::E1000e, "e1000e")], nic.model, editable, {
                    let this = cx.entity();
                    move |m, _, cx| {
                        this.update(cx, |this, cx| {
                            this.edit(id, cx, move |c| {
                                if let Some(n) = c.network.first_mut() {
                                    n.model = m;
                                }
                            })
                        })
                    }
                }),
            ),
            fact("MAC address", nic.mac.clone()),
        ]
    }

    fn page_devices(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![
            group_title("Sound"),
            setting(
                "Sound",
                "virtio-sound for Linux guests, Intel HD Audio for the others.",
                self.toggle(id, "audio", c.audio.enabled, editable, |c| c.audio.enabled = !c.audio.enabled, cx),
            ),
            setting(
                "Microphone",
                "Give the guest the host's microphone.",
                self.toggle(id, "mic", c.audio.microphone, editable && c.audio.enabled, |c| c.audio.microphone = !c.audio.microphone, cx),
            ),
            setting(
                "Sound server",
                "Used when QEMU has it; else the first it has.",
                segmented(
                    "audio-backend",
                    &[(AudioBackend::PipeWire, "PipeWire"), (AudioBackend::PulseAudio, "PulseAudio"), (AudioBackend::Alsa, "ALSA")],
                    c.audio.backend,
                    editable && c.audio.enabled,
                    {
                        let this = cx.entity();
                        move |b, _, cx| this.update(cx, |this, cx| this.edit(id, cx, move |c| c.audio.backend = b))
                    },
                ),
            ),
            group_title("Firmware"),
            setting(
                "Firmware",
                if self.hw.firmwares == 0 {
                    "No UEFI firmware is installed on this host (edk2-ovmf)."
                } else {
                    "UEFI for every modern system; BIOS for old ones (x86 only)."
                },
                segmented("fw", &[(FirmwareKind::Uefi, "UEFI"), (FirmwareKind::Bios, "BIOS")], c.firmware.kind, editable, {
                    let this = cx.entity();
                    move |k, _, cx| {
                        this.update(cx, |this, cx| {
                            this.edit(id, cx, move |c| {
                                c.firmware.kind = k;
                                if k == FirmwareKind::Bios {
                                    c.firmware.secure_boot = false;
                                }
                            })
                        })
                    }
                }),
            ),
            setting(
                "Secure Boot",
                "Windows 11 expects it. Test-signed drivers need it off.",
                self.toggle(
                    id,
                    "sb",
                    c.firmware.secure_boot,
                    editable && c.firmware.kind == FirmwareKind::Uefi,
                    |c| c.firmware.secure_boot = !c.firmware.secure_boot,
                    cx,
                ),
            ),
            setting(
                "TPM 2.0",
                if self.hw.caps.swtpm.is_some() { "An emulated TPM (swtpm), which Windows 11 requires." } else { "Needs swtpm, which is not installed." },
                self.toggle(id, "tpm", c.firmware.tpm, editable, |c| c.firmware.tpm = !c.firmware.tpm, cx),
            ),
            group_title("Camera"),
        ];
        let mut choices: Vec<(Option<PathBuf>, String)> = vec![(None, "None".into())];
        choices.extend(self.hw.cameras.iter().map(|cam| (Some(cam.path.clone()), cam.name.clone())));
        for (i, (path, name)) in choices.into_iter().enumerate() {
            let selected = c.camera.device == path;
            let detail = path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "No camera through the CUBE device.".into());
            out.push(setting(
                name,
                detail,
                switch(SharedString::from(format!("cam-{i}")), selected, editable && !selected, {
                    cx.listener(move |this, _, _, cx| {
                        let path = path.clone();
                        this.edit(id, cx, move |c| {
                            c.camera.device = path;
                            if c.camera.width == 0 {
                                c.camera.width = 1280;
                                c.camera.height = 720;
                                c.camera.fps = 30;
                            }
                        })
                    })
                }),
            ));
        }
        out.push(
            muted("The CUBE device carries the camera's frames to the guest agent (Linux guests). For a Windows guest, pass the camera through as USB.")
                .pt_1()
                .into_any_element(),
        );
        out
    }

    fn page_passthrough(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![group_title("PCI devices (VFIO)")];
        if !self.hw.caps.iommu {
            out.push(
                callout(Severity::Warning, "The IOMMU is off: enable VT-d or AMD-Vi in the firmware and boot with intel_iommu=on or amd_iommu=on.")
                    .into_any_element(),
            );
        } else {
            let candidates = self.hw.pci.iter().filter(|d| matches!(d.class >> 16, 0x01 | 0x02 | 0x03 | 0x04 | 0x0c | 0x12)).filter(|d| d.class >> 8 != 0x0c05);
            for d in candidates {
                let addr = d.address.to_string();
                let on = c.passthrough.pci.iter().any(|p| p.address == addr);
                let title = format!("{}{}", d.display_name(), if d.physfn.is_some() { " (SR-IOV VF)" } else { "" });
                let detail = format!(
                    "{addr} · IOMMU group {} · {}",
                    d.iommu_group.map(|g| g.to_string()).unwrap_or_else(|| "-".into()),
                    d.driver.clone().unwrap_or_else(|| "no driver".into())
                );
                out.push(setting(
                    title,
                    detail,
                    switch(
                        SharedString::from(format!("pci-{addr}")),
                        on,
                        editable,
                        cx.listener(move |this, _, _, cx| {
                            let addr = addr.clone();
                            this.edit(id, cx, move |c| toggle_pci(c, &addr))
                        }),
                    ),
                ));
            }
        }
        out.push(group_title("USB devices"));
        let live = self.running.get(&id).map(|r| r.machine.clone());
        for d in &self.hw.usb {
            let dev_id = d.id();
            let (vendor, product) = (d.vendor, d.product);
            let on = c.passthrough.usb.iter().any(|u| u.id.as_deref() == Some(dev_id.as_str()));
            let name = d.display_name();
            let live = live.clone();
            out.push(setting(
                name.clone(),
                format!("{dev_id} · bus {} port {}", d.bus, d.port),
                switch(
                    SharedString::from(format!("usb-{}-{}", d.bus, d.port)),
                    on,
                    true,
                    cx.listener(move |this, _, _, cx| {
                        let qom_id = format!("usb-{vendor:04x}-{product:04x}");
                        if let Some(m) = &live {
                            let result = if on { m.detach_usb(&qom_id) } else { m.attach_usb(&qom_id, vendor, product) };
                            if let Err(e) = result {
                                this.notify(format!("USB: {e}"), Severity::Error);
                            }
                        }
                        let (dev_id, name) = (dev_id.clone(), name.clone());
                        // Remembered for the next start (saved only while stopped).
                        if let Some(entry) = this.entries.iter_mut().find(|e| e.config.id == id) {
                            let list = &mut entry.config.passthrough.usb;
                            if let Some(i) = list.iter().position(|u| u.id.as_deref() == Some(dev_id.as_str())) {
                                list.remove(i);
                            } else {
                                list.push(UsbPassthrough { id: Some(dev_id), port: None, label: name });
                            }
                            let config = entry.config.clone();
                            if !this.running.contains_key(&id)
                                && let Err(e) = this.store.save(&config)
                            {
                                this.notify(e.to_string(), Severity::Error);
                            }
                        }
                        cx.notify();
                    }),
                ),
            ));
        }
        if self.hw.usb.is_empty() {
            out.push(muted("No USB devices.").py_2().into_any_element());
        }
        out
    }

    fn page_agent(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![group_title("CUBE device")];
        if !self.hw.caps.qemu_features.vfio_user {
            out.push(
                callout(Severity::Warning, "This QEMU has no vfio-user client (QEMU 10.1 or later): the machine will start without the CUBE device.")
                    .into_any_element(),
            );
        }
        let on = editable && c.cube.enabled;
        out.extend([
            setting(
                "CUBE device",
                "A PCIe device of VirtualCUBE's own, through which the guest agent works: clipboard, screen size, clock, power, capture, camera.",
                self.toggle(id, "cube", c.cube.enabled, editable, |c| c.cube.enabled = !c.cube.enabled, cx),
            ),
            setting(
                "Share the clipboard",
                "Text copied on one side can be pasted on the other.",
                self.toggle(id, "clip", c.cube.clipboard, on, |c| c.cube.clipboard = !c.cube.clipboard, cx),
            ),
            setting(
                "Keep the clock in step",
                "Sets the guest's clock at start and after a pause.",
                self.toggle(id, "time", c.cube.time_sync, on, |c| c.cube.time_sync = !c.cube.time_sync, cx),
            ),
            setting(
                "Resize the screen with the window",
                "The guest's resolution follows the Screen tab.",
                self.toggle(id, "resize", c.cube.auto_resize, editable, |c| c.cube.auto_resize = !c.cube.auto_resize, cx),
            ),
            setting(
                "Attach the Guest Tools CD",
                if self.install.tools_iso.is_some() {
                    "The CD with the agent's installers for Windows and Linux."
                } else {
                    "The Guest Tools CD is not installed on this host."
                },
                self.toggle(id, "tools", c.cube.tools_iso, on, |c| c.cube.tools_iso = !c.cube.tools_iso, cx),
            ),
            setting(
                "Shared memory",
                "Frames and messages cross here without copies. 32 MiB or more for a camera; more for large screens captured from a passed-through GPU.",
                stepper(
                    "shm",
                    format!("{} MiB", c.cube.shm_mib),
                    on,
                    cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.shm_mib = (c.cube.shm_mib / 2).max(16))),
                    cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.shm_mib = (c.cube.shm_mib * 2).min(1024))),
                ),
            ),
        ]);
        out
    }

    fn page_vr(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let vr = self.hw.vr.clone();
        let mut out = vec![group_title("A headset for the guest")];
        out.push(setting(
            "Pass VR hardware through",
            "When the machine starts, every headset, controller receiver and tracking dongle plugged into the host goes to the guest, for its own VR runtime (SteamVR, Meta Quest Link, Windows Mixed Reality).",
            self.toggle(id, "vr-pass", c.vr.passthrough, editable, |c| c.vr.passthrough = !c.vr.passthrough, cx),
        ));
        if vr.usb.is_empty() {
            out.push(muted("No VR hardware is plugged in now.").py_1().into_any_element());
        }
        for d in &vr.usb {
            let role = match d.role {
                VrRole::Headset => "Headset",
                VrRole::Controller => "Controller",
                VrRole::Tracking => "Tracking",
            };
            out.push(fact(role, format!("{} ({}, bus {} port {})", d.label, d.device.id(), d.device.bus, d.device.port)));
        }
        for hmd in &vr.displays {
            let gpu = hmd.gpu.clone();
            let name = hmd.name.clone().unwrap_or_else(|| format!("{} {:04x}", hmd.manufacturer, hmd.product));
            let passed = gpu.as_ref().is_some_and(|g| c.passthrough.pci.iter().any(|p| p.address == *g));
            let gpu_name = gpu.as_ref().and_then(|g| self.hw.pci.iter().find(|d| d.address.to_string() == *g)).map(|d| d.display_name());
            let text = match (&gpu, passed) {
                (Some(g), false) => format!(
                    "{name} is connected to {} ({g}). Its display reaches the guest only with that GPU passed through.",
                    gpu_name.clone().unwrap_or_else(|| "a GPU".into())
                ),
                (Some(g), true) => format!("{name} is connected to {g}, which this machine gets."),
                (None, _) => format!("{name} is connected on {}.", hmd.connector),
            };
            out.push(callout(if passed { Severity::Success } else { Severity::Info }, text).into_any_element());
            if let (Some(g), false) = (gpu, passed) {
                out.push(
                    div()
                        .child(Button::new("vr-pass-gpu", "Pass this GPU through").icon(IconName::Gpu).disabled(!editable || !self.hw.caps.iommu).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let g = g.clone();
                                let siblings = this.gpu_functions(&g);
                                this.edit(id, cx, move |c| {
                                    for a in siblings {
                                        if !c.passthrough.pci.iter().any(|p| p.address == a) {
                                            c.passthrough.pci.push(PciPassthrough { address: a, rom: None, primary: false });
                                        }
                                    }
                                    c.gpu.mode = GpuMode::Passthrough;
                                })
                            }),
                        ))
                        .into_any_element(),
                );
            }
        }
        out.push(group_title("The guest's screen in a headset"));
        let runtime = self.hw.xr_runtime.as_ref().map(|r| r.name.clone());
        out.push(setting(
            "Show the screen in the headset at start",
            match &runtime {
                Some(name) => format!("Through the host's OpenXR runtime, {name}: a large screen in front of you, which stays in place as you move."),
                None => "Needs an OpenXR runtime on the host (Monado, WiVRn, ALVR or SteamVR), set as the active runtime.".to_owned(),
            },
            self.toggle(id, "vr-show", c.vr.show_in_headset, editable, |c| c.vr.show_in_headset = !c.vr.show_in_headset, cx),
        ));
        if let Some(r) = self.running.get(&id) {
            let showing = r.headset.as_ref().map(|v| v.state());
            let label = match &showing {
                Some(vcube_xr::ViewerState::Starting) => "Connecting to the headset…".to_owned(),
                Some(vcube_xr::ViewerState::Running { system }) => format!("Showing in {system}"),
                _ => "Not shown in a headset".to_owned(),
            };
            out.push(setting(
                "Now",
                label,
                Button::new("vr-now", if showing.is_some() { "Stop" } else { "Show in headset" })
                    .icon(IconName::Headset)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_headset(id, cx))),
            ));
        }
        out
    }

    /// The functions of the GPU at `address`'s slot that can be passed through (its audio,
    /// USB-C controller and the like go with it).
    fn gpu_functions(&self, address: &str) -> Vec<String> {
        let Some(addr) = vcube_core::host::pci::PciAddress::parse(address) else { return vec![address.to_owned()] };
        let mut out: Vec<String> = self
            .hw
            .pci
            .iter()
            .filter(|d| d.address.domain == addr.domain && d.address.bus == addr.bus && d.address.device == addr.device && !d.is_bridge())
            .map(|d| d.address.to_string())
            .collect();
        if out.is_empty() {
            out.push(address.to_owned());
        }
        out
    }

    /// Asks for a file, then calls `then` with it.
    pub(super) fn pick_file(
        &mut self,
        prompt: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(prompt.into()) });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| then(this, path, cx));
            }
        })
        .detach();
    }
}

/// Adds or removes a PCI device; a machine without any left cannot have a passed-through GPU.
fn toggle_pci(c: &mut VmConfig, addr: &str) {
    if let Some(i) = c.passthrough.pci.iter().position(|p| p.address == addr) {
        c.passthrough.pci.remove(i);
    } else {
        c.passthrough.pci.push(PciPassthrough { address: addr.to_owned(), rom: None, primary: false });
    }
    if c.passthrough.pci.is_empty() && c.gpu.mode == GpuMode::Passthrough {
        c.gpu.mode = GpuMode::Basic;
    }
}
