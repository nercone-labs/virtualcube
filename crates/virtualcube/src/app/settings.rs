//! A machine's settings: categories on the left, one setting a row on the right, each saying
//! what it does. A search finds settings in every category. Settings change while the machine
//! is off; USB devices also while it runs.

use super::{State, Workspace, gib};
use crate::i18n::{t, tf};
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Severity, Variant, callout, card, fact, icon, list_row, muted, segmented, setting_row, stepper, switch};
use gpui::{AnyElement, Context, Focusable, SharedString, Window, div, prelude::*, px};
use std::path::PathBuf;
use uuid::Uuid;
use vcube_core::config::*;
use vcube_core::host::vr::VrRole;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsPage {
    #[default]
    General,
    Processor,
    Graphics,
    Storage,
    Network,
    Devices,
    Passthrough,
    Agent,
    Vr,
}

fn pages() -> [(SettingsPage, Icon, &'static str); 9] {
    [
        (SettingsPage::General, Icon::Info, t("General")),
        (SettingsPage::Processor, Icon::Cpu, t("Processor and memory")),
        (SettingsPage::Graphics, Icon::Monitor, t("Graphics and screen")),
        (SettingsPage::Storage, Icon::Disk, t("Storage")),
        (SettingsPage::Network, Icon::Network, t("Network")),
        (SettingsPage::Devices, Icon::Sound, t("Sound, firmware and camera")),
        (SettingsPage::Passthrough, Icon::Usb, t("Passthrough")),
        (SettingsPage::Agent, Icon::Cube, t("Guest agent")),
        (SettingsPage::Vr, Icon::Headset, t("VR")),
    ]
}

/// One thing on a settings page.
enum Item {
    Section(SharedString),
    Row { title: SharedString, description: SharedString, control: AnyElement },
    Note(AnyElement),
}

fn row(title: impl Into<SharedString>, description: impl Into<SharedString>, control: impl IntoElement) -> Item {
    Item::Row { title: title.into(), description: description.into(), control: control.into_any_element() }
}

fn section(title: &'static str) -> Item {
    Item::Section(title.into())
}

type Edit = fn(&mut VmConfig);

impl Workspace {
    pub(super) fn render_settings(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let th = p();
        let Some(entry) = self.entry(id).cloned() else { return div().into_any_element() };
        let page = self.settings_page.get(&id).copied().unwrap_or_default();
        let editable = self.state(id) == State::Off;
        let c = &entry.config;
        let query = self.settings_search.read(cx).text().trim().to_lowercase();

        let nav = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .gap(px(2.))
            .w(px(240.))
            .flex_none()
            .p_3()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(th.border)
            .child(div().pb_2().child(self.settings_search.clone()))
            .children(pages().into_iter().map(|(pg, ic, label)| {
                let selected = pg == page && query.is_empty();
                list_row(SharedString::from(format!("page-{pg:?}")), selected)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.settings_page.insert(id, pg);
                        this.settings_search.update(cx, |s, cx| s.set_text("", cx));
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }))
                    .child(icon(ic, if selected { th.accent } else { th.text_muted }))
                    .child(div().flex_1().min_w_0().truncate().child(label))
            }));

        let mut items: Vec<Item> = Vec::new();
        let searching = !query.is_empty();
        let shown: Vec<(SettingsPage, &'static str)> = if searching { pages().iter().map(|(p, _, l)| (*p, *l)).collect() } else { vec![(page, "")] };
        let mut matches = 0;
        for (pg, label) in shown {
            let page_items = self.page_items(pg, id, c, &entry.dir, editable, window, cx);
            if !searching {
                items.extend(page_items);
                continue;
            }
            let found: Vec<Item> = page_items
                .into_iter()
                .filter(|i| matches!(i, Item::Row { title, description, .. } if title.to_lowercase().contains(&query) || description.to_lowercase().contains(&query)))
                .collect();
            if !found.is_empty() {
                matches += found.len();
                items.push(Item::Section(label.into()));
                items.extend(found);
            }
        }

        // Rows go into cards, one per section.
        let mut content: Vec<AnyElement> = Vec::new();
        if !editable {
            content.push(
                callout(Severity::Info, t("Settings can be changed while the machine is off. USB devices can be plugged in and out while it runs."))
                    .into_any_element(),
            );
        }
        if searching && matches == 0 {
            content.push(muted(t("No setting matches the search.")).py_4().into_any_element());
        }
        let mut group: Vec<AnyElement> = Vec::new();
        let flush = |group: &mut Vec<AnyElement>, content: &mut Vec<AnyElement>| {
            if !group.is_empty() {
                content.push(card().overflow_hidden().children(std::mem::take(group)).into_any_element());
            }
        };
        for item in items {
            match item {
                Item::Section(title) => {
                    flush(&mut group, &mut content);
                    content.push(crate::ui::section_title(title));
                }
                Item::Row { title, description, control } => group.push(setting_row(title, description, control)),
                Item::Note(e) => {
                    flush(&mut group, &mut content);
                    content.push(e);
                }
            }
        }
        flush(&mut group, &mut content);

        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(nav)
            .child(
                div()
                    .id(SharedString::from(format!("settings-{id}")))
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(div().max_w(px(860.)).px_8().py_6().flex().flex_col().children(content)),
            )
            .into_any_element()
    }

    /// A switch bound to a boolean of the configuration.
    fn toggle(&self, id: Uuid, key: &str, on: bool, enabled: bool, flip: Edit, cx: &mut Context<Self>) -> impl IntoElement {
        switch(SharedString::from(format!("{key}-{id}")), on, enabled, cx.listener(move |this, _, _, cx| this.edit(id, cx, flip)))
    }

    /// A choice bound to the configuration.
    #[allow(clippy::too_many_arguments)]
    fn choice<T: Copy + PartialEq + 'static>(
        &self,
        id: Uuid,
        key: &str,
        options: &[(T, &str)],
        current: T,
        enabled: bool,
        set: fn(&mut VmConfig, T),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let options: Vec<(T, SharedString)> = options.iter().map(|(v, l)| (*v, SharedString::from(l.to_string()))).collect();
        let this = cx.entity();
        segmented(&format!("{key}-{id}"), &options, current, enabled, move |v, _, cx| this.update(cx, |this, cx| this.edit(id, cx, move |c| set(c, v))))
    }

    #[allow(clippy::too_many_arguments)]
    fn page_items(
        &mut self,
        page: SettingsPage,
        id: Uuid,
        c: &VmConfig,
        dir: &std::path::Path,
        editable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Item> {
        match page {
            SettingsPage::General => self.page_general(id, c, editable, window, cx),
            SettingsPage::Processor => self.page_processor(id, c, editable, cx),
            SettingsPage::Graphics => self.page_graphics(id, c, editable, cx),
            SettingsPage::Storage => self.page_storage(id, c, dir, editable, cx),
            SettingsPage::Network => self.page_network(id, c, editable, cx),
            SettingsPage::Devices => self.page_devices(id, c, editable, cx),
            SettingsPage::Passthrough => self.page_passthrough(id, c, editable, cx),
            SettingsPage::Agent => self.page_agent(id, c, editable, cx),
            SettingsPage::Vr => self.page_vr(id, c, editable, cx),
        }
    }

    fn page_general(&mut self, id: Uuid, c: &VmConfig, editable: bool, _window: &mut Window, cx: &mut Context<Self>) -> Vec<Item> {
        vec![
            section(t("General")),
            row(
                t("Name"),
                t("Shown in the library and the window's title."),
                Button::new(SharedString::from(format!("rename-{id}")), t("Rename…")).disabled(!editable).on_click(cx.listener(move |this, _, window, cx| {
                    this.start_rename(id, window, cx);
                })),
            ),
            row(
                t("System"),
                t("Picks the devices a fresh installer of that system can use."),
                self.choice(
                    id,
                    "os",
                    &[(GuestOs::Linux, "Linux"), (GuestOs::Windows, "Windows"), (GuestOs::Other, t("Other"))],
                    c.os,
                    editable,
                    |c, os| c.os = os,
                    cx,
                ),
            ),
        ]
    }

    fn page_processor(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<Item> {
        let scanned = self.hw.is_some();
        let (max_cpus, memory_mib, hugepages) = self.hw.as_ref().map(|h| (h.caps.cpus.max(1), h.caps.memory_mib, h.caps.hugepages)).unwrap_or((512, 0, (0, 0)));
        // Until the host is scanned its memory is unknown: no limit, rather than 1 GiB.
        let max_mem = if memory_mib == 0 { u64::MAX / 1024 } else { (memory_mib / 1024).max(1) };
        let warn = c.memory.size_mib > memory_mib * 3 / 4 && memory_mib > 0;
        let mut out = vec![
            section(t("Processor")),
            row(
                t("Virtual CPUs"),
                tf("The host has {n}.", &[("n", &max_cpus)]),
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
                            c.cpu.vcpus = (c.cpu.vcpus + c.cpu.threads).min(max_cpus.max(c.cpu.threads)).max(c.cpu.vcpus);
                            c.cpu.pin.clear();
                        })
                    }),
                ),
            ),
            row(
                t("Threads per core"),
                t("Two present SMT siblings to the guest, which matches host cores pinned in pairs."),
                self.choice(
                    id,
                    "threads",
                    &[(1u32, "1"), (2, "2")],
                    c.cpu.threads,
                    editable,
                    |c, th| {
                        c.cpu.threads = th;
                        c.cpu.vcpus = c.cpu.vcpus.div_ceil(th) * th;
                        c.cpu.pin.clear();
                    },
                    cx,
                ),
            ),
            row(
                t("Pin virtual CPUs"),
                t("Each virtual CPU runs on a host CPU of its own (the last ones, leaving the first to the host): steadier latency for games and audio."),
                switch(
                    SharedString::from(format!("pin-{id}")),
                    !c.cpu.pin.is_empty(),
                    // Pinning picks host CPUs by number, so it waits for the scan.
                    editable && scanned,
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
            section(t("Memory")),
            row(
                t("Memory"),
                tf("The host has {mem}.", &[("mem", &gib(memory_mib))]),
                stepper(
                    "mem",
                    gib(c.memory.size_mib),
                    editable,
                    cx.listener(move |this, _, _, cx| {
                        this.edit(id, cx, |c| {
                            c.memory.size_mib =
                                if c.memory.size_mib <= 1024 { (c.memory.size_mib / 2).max(256) } else { (c.memory.size_mib / 1024 - 1).max(1) * 1024 }
                        })
                    }),
                    cx.listener(move |this, _, _, cx| {
                        this.edit(id, cx, |c| {
                            // Never less than now, also when the host has less than the machine.
                            let gib = c.memory.size_mib / 1024;
                            c.memory.size_mib = if c.memory.size_mib < 1024 { c.memory.size_mib * 2 } else { (gib + 1).min(max_mem).max(gib) * 1024 }
                        })
                    }),
                ),
            ),
            row(
                t("Huge pages"),
                tf(
                    "Back memory with 2 MiB pages: fewer TLB misses. Reserve them first; {free} of {total} are free.",
                    &[("free", &hugepages.0), ("total", &hugepages.1)],
                ),
                self.toggle(id, "hugepages", c.memory.hugepages, editable, |c| c.memory.hugepages = !c.memory.hugepages, cx),
            ),
            row(
                t("Allocate all memory at start"),
                t("The guest never waits for the host to fault a page in. Always on with PCI passthrough."),
                self.toggle(id, "prealloc", c.memory.prealloc, editable, |c| c.memory.prealloc = !c.memory.prealloc, cx),
            ),
            row(
                t("Memory balloon"),
                t("Lets the host take back memory the guest does not use. Off with PCI passthrough."),
                self.toggle(id, "balloon", c.memory.balloon, editable, |c| c.memory.balloon = !c.memory.balloon, cx),
            ),
        ];
        if warn {
            out.push(Item::Note(
                callout(Severity::Warning, t("This is more than three quarters of the host's memory: the host may start swapping.")).into_any_element(),
            ));
        }
        out
    }

    fn page_graphics(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<Item> {
        let virgl = self.hw.as_ref().is_none_or(|h| h.caps.qemu_features.virgl);
        let mut out = vec![
            section(t("GPU")),
            row(
                t("GPU"),
                match c.gpu.mode {
                    GpuMode::Basic => t("A plain framebuffer every guest can drive."),
                    GpuMode::Virtio3d => t("The host GPU renders for the guest through virglrenderer: OpenGL, Vulkan (Venus) and OpenCL in Linux guests."),
                    GpuMode::Passthrough => {
                        t("A host GPU from the Passthrough page becomes the guest's own, with every API of its driver: Direct3D, Vulkan, OpenCL, HIP, CUDA.")
                    }
                },
                self.choice(
                    id,
                    "gpu",
                    &[(GpuMode::Basic, t("Basic")), (GpuMode::Virtio3d, "3D"), (GpuMode::Passthrough, t("Passthrough"))],
                    c.gpu.mode,
                    editable,
                    |c, m| c.gpu.mode = m,
                    cx,
                ),
            ),
            row(
                t("Vulkan (Venus)"),
                t("Vulkan for the guest, on which Mesa also offers OpenGL (Zink) and OpenCL (Rusticl). Needs QEMU 9.2 and Mesa's venus driver in the guest."),
                self.toggle(id, "venus", c.gpu.venus, editable && c.gpu.mode == GpuMode::Virtio3d, |c| c.gpu.venus = !c.gpu.venus, cx),
            ),
        ];
        if c.gpu.mode == GpuMode::Virtio3d && !virgl {
            out.push(Item::Note(
                callout(Severity::Warning, t("This QEMU was built without virglrenderer: the machine will start with the Basic GPU.")).into_any_element(),
            ));
        }
        if c.gpu.mode == GpuMode::Passthrough && c.passthrough.pci.is_empty() {
            out.push(Item::Note(callout(Severity::Warning, t("Choose the GPU on the Passthrough page.")).into_any_element()));
        }
        out.push(section(t("Screen")));
        out.push(row(
            t("Where the screen is shown"),
            match c.display.mode {
                DisplayMode::Integrated => t("In this window, on the machine's Screen tab."),
                DisplayMode::Window => t("In QEMU's own window, which shows 3D output without a copy."),
                DisplayMode::None => t("Nowhere: servers, or a passed-through GPU with its own monitor."),
            },
            self.choice(
                id,
                "display",
                &[(DisplayMode::Integrated, t("Here")), (DisplayMode::Window, t("QEMU window")), (DisplayMode::None, t("None"))],
                c.display.mode,
                editable,
                |c, m| c.display.mode = m,
                cx,
            ),
        ));
        out.push(row(
            t("Starting resolution"),
            t("With the guest agent, the screen then follows the window."),
            self.choice(
                id,
                "res",
                &[((1280u32, 720u32), "720p"), ((1920, 1080), "1080p"), ((2560, 1440), "1440p"), ((3840, 2160), "4K")],
                (c.display.width, c.display.height),
                editable,
                |c, (w, h)| {
                    c.display.width = w;
                    c.display.height = h;
                },
                cx,
            ),
        ));
        out
    }

    fn page_storage(&mut self, id: Uuid, c: &VmConfig, dir: &std::path::Path, editable: bool, cx: &mut Context<Self>) -> Vec<Item> {
        let mut out = vec![section(t("Disks"))];
        for (i, d) in c.disks.iter().enumerate() {
            let path = if d.path.is_absolute() { d.path.clone() } else { dir.join(&d.path) };
            let size = std::fs::metadata(&path).map(|m| super::bytes(m.len())).unwrap_or_else(|_| t("missing").into());
            out.push(row(
                d.path.display().to_string(),
                tf("{format}, {size} on the host", &[("format", &d.format.as_str()), ("size", &size)]),
                div().flex().items_center().gap_2().child(self.disk_bus(id, i, d.bus, editable, cx)).child(
                    Button::icon_only(SharedString::from(format!("disk-remove-{i}")), Icon::Close)
                        .size(crate::ui::Size::Small)
                        .tooltip(t("Detach (the image file is kept)"))
                        .disabled(!editable)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit(id, cx, move |c| {
                                if i < c.disks.len() {
                                    c.disks.remove(i);
                                }
                            })
                        })),
                ),
            ));
        }
        out.push(Item::Note(
            div()
                .flex()
                .gap_2()
                .py_2()
                .child(
                    Button::new("disk-new", if self.adding_disk.contains(&id) { t("Creating…") } else { t("New disk (64 GiB)") })
                        .icon(Icon::Plus)
                        .disabled(!editable || self.adding_disk.contains(&id))
                        .on_click(cx.listener(move |this, _, window, cx| this.add_disk(id, 64, window, cx))),
                )
                .child(Button::new("disk-attach", t("Attach an image…")).icon(Icon::Folder).disabled(!editable).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.pick_file(t("Attach a disk image"), window, cx, move |this, path, cx| {
                            let format = if path.extension().is_some_and(|e| e == "qcow2") { DiskFormat::Qcow2 } else { DiskFormat::Raw };
                            this.edit(id, cx, move |c| {
                                let bus = if c.os == GuestOs::Linux { DiskBus::Virtio } else { DiskBus::Nvme };
                                c.disks.push(Disk { path, format, bus, cache: DiskCache::None, discard: true, readonly: false, queues: 0 })
                            })
                        })
                    },
                )))
                .into_any_element(),
        ));
        out.push(Item::Note(
            muted(t("virtio is the fastest; Windows needs its drivers first. NVMe works with every Windows installer. SATA works with everything."))
                .text_size(theme::text_small())
                .into_any_element(),
        ));
        out.push(section(t("Disc images")));
        for (i, path) in c.cdroms.iter().enumerate() {
            let missing = !path.exists();
            out.push(row(
                path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string()),
                if missing { tf("{path} (missing)", &[("path", &path.display())]) } else { path.display().to_string() },
                Button::new(SharedString::from(format!("cd-remove-{i}")), t("Remove")).disabled(!editable).on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(id, cx, move |c| {
                        if i < c.cdroms.len() {
                            c.cdroms.remove(i);
                        }
                    })
                })),
            ));
        }
        out.push(Item::Note(
            div()
                .py_2()
                .child(Button::new("cd-add", t("Attach a disc image…")).icon(Icon::Disc).disabled(!editable).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.pick_file(t("Attach a disc image"), window, cx, move |this, path, cx| this.edit(id, cx, move |c| c.cdroms.push(path)));
                    },
                )))
                .into_any_element(),
        ));
        out
    }

    fn disk_bus(&self, id: Uuid, i: usize, bus: DiskBus, editable: bool, cx: &mut Context<Self>) -> gpui::Div {
        let options = [(DiskBus::Virtio, SharedString::from("virtio")), (DiskBus::Nvme, "NVMe".into()), (DiskBus::Sata, "SATA".into())];
        let this = cx.entity();
        segmented(&format!("bus-{i}-{id}"), &options, bus, editable, move |bus, _, cx| {
            this.update(cx, |this, cx| {
                this.edit(id, cx, move |c| {
                    if let Some(d) = c.disks.get_mut(i) {
                        d.bus = bus;
                    }
                })
            })
        })
    }

    fn page_network(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<Item> {
        let Some(nic) = c.network.first() else {
            return vec![
                section(t("Network")),
                Item::Note(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(muted(t("This machine has no network card.")))
                        .child(Button::new("nic-add", t("Add a network card")).icon(Icon::Plus).disabled(!editable).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.edit(id, cx, |c| {
                                    let model = if c.os == GuestOs::Linux { NicModel::Virtio } else { NicModel::E1000e };
                                    c.network.push(Nic { mode: NetMode::User, model, mac: mac_from_uuid(c.id, 0), queues: 0 })
                                })
                            },
                        )))
                        .into_any_element(),
                ),
            ];
        };
        let passt = self.hw.as_ref().is_none_or(|h| h.caps.passt_networking());
        vec![
            section(t("Network card")),
            row(
                t("Connection"),
                match nic.mode {
                    NetMode::User if passt => t("NAT through passt: no privileges, the host's addresses, 64 KiB frames."),
                    NetMode::User => t("NAT through QEMU's slirp (install passt for more speed)."),
                    NetMode::Bridge { .. } => t("On the host's bridge virbr0, through qemu-bridge-helper: the guest is on the LAN."),
                    NetMode::Tap { .. } => t("An existing tap device, with vhost-net."),
                },
                self.choice(
                    id,
                    "net",
                    &[(0u8, "NAT"), (1, t("Bridge virbr0"))],
                    if matches!(nic.mode, NetMode::Bridge { .. }) { 1 } else { 0 },
                    editable && !matches!(nic.mode, NetMode::Tap { .. }),
                    |c, v| {
                        if let Some(n) = c.network.first_mut() {
                            n.mode = if v == 1 { NetMode::Bridge { bridge: "virbr0".into() } } else { NetMode::User };
                        }
                    },
                    cx,
                ),
            ),
            row(
                t("Model"),
                t("virtio-net is the fastest; Intel e1000e has a driver in every Windows installer."),
                self.choice(
                    id,
                    "nic",
                    &[(NicModel::Virtio, "virtio-net"), (NicModel::E1000e, "e1000e")],
                    nic.model,
                    editable,
                    |c, m| {
                        if let Some(n) = c.network.first_mut() {
                            n.model = m;
                        }
                    },
                    cx,
                ),
            ),
            row(t("MAC address"), t("Stays the same across starts."), div().text_color(p().text_muted).child(nic.mac.clone())),
            row(
                t("Remove the network card"),
                t("The guest is offline."),
                Button::new("nic-remove", t("Remove"))
                    .variant(Variant::Danger)
                    .disabled(!editable)
                    .on_click(cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.network.clear()))),
            ),
        ]
    }

    fn page_devices(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<Item> {
        let (firmwares, swtpm, cameras) =
            self.hw.as_ref().map(|h| (h.firmwares.len(), h.caps.swtpm.is_some(), h.cameras.clone())).unwrap_or((1, true, Vec::new()));
        let mut out = vec![
            section(t("Sound")),
            row(
                t("Sound"),
                t("virtio-sound for Linux guests, Intel HD Audio for the others."),
                self.toggle(id, "audio", c.audio.enabled, editable, |c| c.audio.enabled = !c.audio.enabled, cx),
            ),
            row(
                t("Microphone"),
                t("Give the guest the host's microphone."),
                self.toggle(id, "mic", c.audio.microphone, editable && c.audio.enabled, |c| c.audio.microphone = !c.audio.microphone, cx),
            ),
            row(
                t("Sound server"),
                t("Used when QEMU has it; else the first it has."),
                self.choice(
                    id,
                    "audio-backend",
                    &[(AudioBackend::PipeWire, "PipeWire"), (AudioBackend::PulseAudio, "PulseAudio"), (AudioBackend::Alsa, "ALSA")],
                    c.audio.backend,
                    editable && c.audio.enabled,
                    |c, b| c.audio.backend = b,
                    cx,
                ),
            ),
            section(t("Firmware")),
            row(
                t("Firmware"),
                if firmwares == 0 {
                    t("No UEFI firmware is installed on this host (edk2-ovmf).")
                } else {
                    t("UEFI for every modern system; BIOS for old ones (x86 only).")
                },
                self.choice(
                    id,
                    "fw",
                    &[(FirmwareKind::Uefi, "UEFI"), (FirmwareKind::Bios, "BIOS")],
                    c.firmware.kind,
                    editable,
                    |c, k| {
                        c.firmware.kind = k;
                        if k == FirmwareKind::Bios {
                            c.firmware.secure_boot = false;
                        }
                    },
                    cx,
                ),
            ),
            row(
                t("Secure Boot"),
                t("Windows 11 expects it. Test-signed drivers need it off."),
                self.toggle(
                    id,
                    "sb",
                    c.firmware.secure_boot,
                    editable && c.firmware.kind == FirmwareKind::Uefi,
                    |c| c.firmware.secure_boot = !c.firmware.secure_boot,
                    cx,
                ),
            ),
            row(
                "TPM 2.0",
                if swtpm { t("An emulated TPM (swtpm), which Windows 11 requires.") } else { t("Needs swtpm, which is not installed.") },
                self.toggle(id, "tpm", c.firmware.tpm, editable, |c| c.firmware.tpm = !c.firmware.tpm, cx),
            ),
            section(t("Camera")),
        ];
        let mut choices: Vec<(Option<PathBuf>, String)> = vec![(None, t("None").into())];
        choices.extend(cameras.iter().map(|cam| (Some(cam.path.clone()), cam.name.clone())));
        if let Some(dev) = &c.camera.device
            && !choices.iter().any(|(p, _)| p.as_ref() == Some(dev))
        {
            choices.push((Some(dev.clone()), tf("{path} (not connected)", &[("path", &dev.display())])));
        }
        for (i, (path, name)) in choices.into_iter().enumerate() {
            let selected = c.camera.device == path;
            let detail = path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| t("No camera through the CUBE device.").into());
            out.push(row(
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
        out.push(Item::Note(
            muted(t("The CUBE device carries the camera's frames to the guest agent (Linux guests). For a Windows guest, pass the camera through as USB."))
                .text_size(theme::text_small())
                .into_any_element(),
        ));
        out
    }

    fn page_passthrough(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<Item> {
        let mut out = vec![section(t("PCI devices (VFIO)"))];
        let Some(hw) = &self.hw else {
            out.push(Item::Note(muted(t("Scanning the host's hardware…")).into_any_element()));
            return out;
        };
        if !hw.caps.iommu {
            out.push(Item::Note(
                callout(Severity::Warning, t("The IOMMU is off: enable VT-d or AMD-Vi in the firmware and boot with intel_iommu=on or amd_iommu=on."))
                    .into_any_element(),
            ));
        } else {
            let candidates: Vec<_> = hw
                .pci
                .iter()
                .filter(|d| matches!(d.class >> 16, 0x01 | 0x02 | 0x03 | 0x04 | 0x0c | 0x12))
                .filter(|d| d.class >> 8 != 0x0c05)
                .cloned()
                .collect();
            for d in candidates {
                let addr = d.address.to_string();
                let on = c.passthrough.pci.iter().any(|p| p.address == addr);
                let title = format!("{}{}", d.display_name(), if d.physfn.is_some() { " (SR-IOV VF)" } else { "" });
                let detail = tf(
                    "{addr} · IOMMU group {group} · {driver}",
                    &[
                        ("addr", &addr),
                        ("group", &d.iommu_group.map(|g| g.to_string()).unwrap_or_else(|| "-".into())),
                        ("driver", &d.driver.clone().unwrap_or_else(|| t("no driver").into())),
                    ],
                );
                out.push(row(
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
        out.push(section(t("USB devices")));
        let live = self.running.get(&id).map(|r| r.machine.clone());
        let usb = hw.usb.clone();
        for d in &usb {
            let dev_id = d.id();
            let (vendor, product) = (d.vendor, d.product);
            let saved = c.passthrough.usb.iter().any(|u| u.id.as_deref() == Some(dev_id.as_str()));
            let on = match &live {
                Some(m) => saved || m.usb_attached(vendor, product),
                None => saved,
            };
            let name = d.display_name();
            let live = live.clone();
            out.push(row(
                name.clone(),
                tf("{id} · bus {bus} port {port}", &[("id", &dev_id), ("bus", &d.bus), ("port", &d.port)]),
                switch(
                    SharedString::from(format!("usb-{}-{}", d.bus, d.port)),
                    on,
                    true,
                    cx.listener(move |this, _, _, cx| {
                        match &live {
                            // While running: plug in or out now; the configuration is not changed.
                            Some(_) => {
                                this.control(id, cx, move |m| {
                                    if on { m.detach_usb(vendor, product) } else { m.attach_usb(vendor, product) }.map_err(|e| format!("USB: {e}"))
                                });
                            }
                            None => {
                                let (dev_id, name) = (dev_id.clone(), name.clone());
                                this.edit(id, cx, move |c| {
                                    let list = &mut c.passthrough.usb;
                                    if let Some(i) = list.iter().position(|u| u.id.as_deref() == Some(dev_id.as_str())) {
                                        list.remove(i);
                                    } else {
                                        list.push(UsbPassthrough { id: Some(dev_id), port: None, label: name });
                                    }
                                });
                            }
                        }
                    }),
                ),
            ));
        }
        if usb.is_empty() {
            out.push(Item::Note(muted(t("No USB devices.")).py_2().into_any_element()));
        }
        out
    }

    fn page_agent(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<Item> {
        let mut out = vec![section(t("CUBE device"))];
        if self.hw.as_ref().is_some_and(|h| !h.caps.qemu_features.vfio_user) {
            out.push(Item::Note(
                callout(Severity::Warning, t("This QEMU has no vfio-user client (QEMU 10.1 or later): the machine will start without the CUBE device."))
                    .into_any_element(),
            ));
        }
        let on = editable && c.cube.enabled;
        out.extend([
            row(
                t("CUBE device"),
                t("A PCIe device of VirtualCUBE's own, through which the guest agent works: clipboard, screen size, clock, power, capture, camera."),
                self.toggle(id, "cube", c.cube.enabled, editable, |c| c.cube.enabled = !c.cube.enabled, cx),
            ),
            row(
                t("Share the clipboard"),
                t("Text copied on one side can be pasted on the other."),
                self.toggle(id, "clip", c.cube.clipboard, on, |c| c.cube.clipboard = !c.cube.clipboard, cx),
            ),
            row(
                t("Keep the clock in step"),
                t("Sets the guest's clock when the agent connects."),
                self.toggle(id, "time", c.cube.time_sync, on, |c| c.cube.time_sync = !c.cube.time_sync, cx),
            ),
            row(
                t("Resize the screen with the window"),
                t("The guest's resolution follows the Screen tab."),
                self.toggle(id, "resize", c.cube.auto_resize, editable, |c| c.cube.auto_resize = !c.cube.auto_resize, cx),
            ),
            row(
                t("Attach the Guest Tools CD"),
                if self.install.tools_iso.is_some() {
                    t("The CD with the agent's installers for Windows and Linux.")
                } else {
                    t("The Guest Tools CD is not installed on this host.")
                },
                self.toggle(id, "tools", c.cube.tools_iso, on, |c| c.cube.tools_iso = !c.cube.tools_iso, cx),
            ),
            row(
                t("Shared memory"),
                t("Frames and messages cross here without copies. 32 MiB or more for a camera; more for large screens captured from a passed-through GPU."),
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

    fn page_vr(&mut self, id: Uuid, c: &VmConfig, editable: bool, cx: &mut Context<Self>) -> Vec<Item> {
        let mut out = vec![section(t("A headset for the guest"))];
        out.push(row(
            t("Pass VR hardware through"),
            t("When the machine starts, every headset, controller receiver and tracking dongle plugged into the host goes to the guest, for its own VR runtime."),
            self.toggle(id, "vr-pass", c.vr.passthrough, editable, |c| c.vr.passthrough = !c.vr.passthrough, cx),
        ));
        let Some(hw) = &self.hw else { return out };
        let vr = hw.vr.clone();
        let iommu = hw.caps.iommu;
        if vr.usb.is_empty() {
            out.push(Item::Note(muted(t("No VR hardware is plugged in now.")).py_1().into_any_element()));
        }
        for d in &vr.usb {
            let role = match d.role {
                VrRole::Headset => t("Headset"),
                VrRole::Controller => t("Controller"),
                VrRole::Tracking => t("Tracking"),
            };
            out.push(Item::Note(fact(role, format!("{} ({}, bus {} port {})", d.label, d.device.id(), d.device.bus, d.device.port))));
        }
        for hmd in &vr.displays {
            let gpu = hmd.gpu.clone();
            let name = hmd.name.clone().unwrap_or_else(|| format!("{} {:04x}", hmd.manufacturer, hmd.product));
            let passed = gpu.as_ref().is_some_and(|g| c.passthrough.pci.iter().any(|p| p.address == *g));
            let text = match (&gpu, passed) {
                (Some(g), false) => {
                    tf("{name} is connected to {gpu}. Its display reaches the guest only with that GPU passed through.", &[("name", &name), ("gpu", g)])
                }
                (Some(g), true) => tf("{name} is connected to {gpu}, which this machine gets.", &[("name", &name), ("gpu", g)]),
                (None, _) => tf("{name} is connected on {connector}.", &[("name", &name), ("connector", &hmd.connector)]),
            };
            out.push(Item::Note(callout(if passed { Severity::Success } else { Severity::Info }, text).into_any_element()));
            if let (Some(g), false) = (gpu, passed) {
                out.push(Item::Note(
                    div()
                        .child(Button::new("vr-pass-gpu", t("Pass this GPU through")).icon(Icon::Gpu).disabled(!editable || !iommu).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let siblings = this.gpu_functions(&g);
                                this.edit(id, cx, move |c| {
                                    for a in siblings {
                                        if !c.passthrough.pci.iter().any(|p| p.address == a) {
                                            c.passthrough.pci.push(PciPassthrough { address: a, rom: None, primary: false });
                                        }
                                    }
                                    c.gpu.mode = GpuMode::Passthrough;
                                })
                            },
                        )))
                        .into_any_element(),
                ));
            }
        }
        out.push(section(t("The guest's screen in a headset")));
        let runtime = hw.xr_runtime.as_ref().map(|r| r.name.clone());
        out.push(row(
            t("Show the screen in the headset at start"),
            match &runtime {
                Some(name) => {
                    tf("Through the host's OpenXR runtime, {name}: a large screen in front of you, which stays in place as you move.", &[("name", name)])
                }
                None => t("Needs an OpenXR runtime on the host (Monado, WiVRn, ALVR or SteamVR), set as the active runtime.").to_owned(),
            },
            self.toggle(id, "vr-show", c.vr.show_in_headset, editable, |c| c.vr.show_in_headset = !c.vr.show_in_headset, cx),
        ));
        out
    }

    /// The functions of the GPU at `address`'s slot (its audio, USB-C controller and the like
    /// go with it).
    fn gpu_functions(&self, address: &str) -> Vec<String> {
        let Some(addr) = vcube_core::host::pci::PciAddress::parse(address) else { return vec![address.to_owned()] };
        let mut out: Vec<String> = self
            .hw
            .iter()
            .flat_map(|h| h.pci.iter())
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
        cx.spawn_in(window, async move |this, cx| match rx.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| then(this, path, cx));
                }
            }
            Ok(Err(e)) => {
                let _ = this.update(cx, |this, cx| {
                    this.notify(tf("The file chooser could not open: {error}", &[("error", &e)]), Severity::Error);
                    cx.notify();
                });
            }
            _ => {}
        })
        .detach();
    }

    /// Creates a new qcow2 disk in the machine's folder and attaches it.
    fn add_disk(&mut self, id: Uuid, gib: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entry(id).cloned() else { return };
        if !self.adding_disk.insert(id) {
            return;
        }
        // A name no file and no disk of the configuration has.
        let used = |n: &str| entry.dir.join(n).exists() || entry.config.disks.iter().any(|d| d.path == std::path::Path::new(n));
        let Some(name) = (0..1000).map(|i| format!("disk{i}.qcow2")).find(|n| !used(n)) else {
            self.adding_disk.remove(&id);
            return;
        };
        let path = entry.dir.join(&name);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { vcube_vmm::machine::create_disk(&path, gib, DiskFormat::Qcow2) }).await;
            let _ = this.update(cx, |this, cx| {
                this.adding_disk.remove(&id);
                match result {
                    Ok(()) => this.edit(id, cx, move |c| {
                        let bus = if c.os == GuestOs::Linux { DiskBus::Virtio } else { DiskBus::Nvme };
                        c.disks.push(Disk {
                            path: name.into(),
                            format: DiskFormat::Qcow2,
                            bus,
                            cache: DiskCache::None,
                            discard: true,
                            readonly: false,
                            queues: 0,
                        })
                    }),
                    Err(e) => this.notify(tf("The disk could not be created: {error}", &[("error", &e)]), Severity::Error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for a new name in a dialog: it is taken when submitted.
    fn start_rename(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.entry(id).map(|e| e.config.name.clone()) else { return };
        self.dialog = Some(super::overlays::Dialog::Rename(id));
        self.rename.update(cx, |input, cx| input.set_text(name, cx));
        let focus = self.rename.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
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
