//! The main window: the machines on the left, the selected one on the right.

use crate::console::ConsoleView;
use crate::text_input::TextInput;
use crate::theme;
use crate::widgets::{badge, button, button_disabled, fact, row, section, segmented, stepper, toggle};
use cube_protocol::message::gpu_api;
use gpui::{AnyElement, ClipboardItem, Context, Entity, Focusable, SharedString, Task, Window, div, prelude::*, px};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;
use vcube_core::config::*;
use vcube_core::host::{self, HostCapabilities};
use vcube_core::store::{Entry, Store};
use vcube_vmm::{Install, Machine, MachineEvent};

struct Running {
    machine: Arc<Machine>,
    events: crossbeam_channel::Receiver<MachineEvent>,
    console: Entity<ConsoleView>,
    paused: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Details,
    Console,
    NewVm,
}

struct NewVmForm {
    name: Entity<TextInput>,
    iso: Entity<TextInput>,
    os: GuestOs,
    vcpus: u32,
    memory_gib: u64,
    disk_gib: u64,
}

/// What the host has, read once and on demand ("Rescan").
struct Hardware {
    caps: HostCapabilities,
    pci: Vec<host::pci::PciDevice>,
    usb: Vec<host::usb::UsbDevice>,
    cameras: Vec<host::media::Camera>,
}

impl Hardware {
    fn scan() -> Self {
        Self { caps: HostCapabilities::detect(), pci: host::pci::list(), usb: host::usb::list(), cameras: host::media::cameras() }
    }
}

pub struct VirtualCube {
    store: Store,
    entries: Vec<Entry>,
    selected: Option<Uuid>,
    running: HashMap<Uuid, Running>,
    starting: Vec<Uuid>,
    page: Page,
    form: NewVmForm,
    hw: Hardware,
    install: Arc<Install>,
    message: Option<(SharedString, bool)>,
    confirm_delete: Option<Uuid>,
    host_clipboard: String,
    /// When closing the window was refused because machines run: closing again soon after
    /// turns them off.
    close_refused: Option<std::time::Instant>,
    _poll: Task<()>,
}

fn gib(mib: u64) -> String {
    if mib.is_multiple_of(1024) { format!("{} GiB", mib / 1024) } else { format!("{:.1} GiB", mib as f64 / 1024.0) }
}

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

impl VirtualCube {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| this.update(cx, |this, cx| this.should_close(cx)).unwrap_or(true));
        let store = Store::user().unwrap_or_else(|_| Store::at("virtualcube-machines"));
        let entries = store.list();
        let selected = entries.first().map(|e| e.config.id);
        let poll = cx.spawn_in(window, async move |this, cx| {
            let mut ticks = 0u32;
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                ticks += 1;
                let sync_clipboard = ticks.is_multiple_of(10);
                if this.update_in(cx, |this, window, cx| this.poll(sync_clipboard, window, cx)).is_err() {
                    return;
                }
            }
        });
        Self {
            store,
            entries,
            selected,
            running: HashMap::new(),
            starting: Vec::new(),
            page: Page::Details,
            form: NewVmForm {
                name: cx.new(|cx| TextInput::new(cx, "Name", "")),
                iso: cx.new(|cx| TextInput::new(cx, "/path/to/installer.iso (optional)", "")),
                os: GuestOs::Linux,
                vcpus: 4,
                memory_gib: 8,
                disk_gib: 64,
            },
            hw: Hardware::scan(),
            install: Arc::new(Install::detect()),
            message: None,
            confirm_delete: None,
            host_clipboard: String::new(),
            close_refused: None,
            _poll: poll,
        }
    }

    fn poll(&mut self, sync_clipboard: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let mut stopped = Vec::new();
        let mut changed = false;
        for (id, r) in &mut self.running {
            for ev in r.events.try_iter() {
                changed = true;
                match ev {
                    MachineEvent::Stopped { error } => {
                        if let Some(e) = error {
                            self.message = Some((e.into(), true));
                        }
                        stopped.push(*id);
                    }
                    MachineEvent::Paused => r.paused = true,
                    MachineEvent::Running => r.paused = false,
                    MachineEvent::Clipboard(text) => {
                        self.host_clipboard = text.clone();
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    MachineEvent::GuestChanged => {}
                }
            }
        }
        for id in stopped {
            self.running.remove(&id);
            if self.selected == Some(id) && self.page == Page::Console {
                self.page = Page::Details;
            }
        }
        if sync_clipboard
            && !self.running.is_empty()
            && let Some(text) = cx.read_from_clipboard().and_then(|i| i.text())
            && text != self.host_clipboard
        {
            self.host_clipboard = text.clone();
            for r in self.running.values() {
                r.machine.set_clipboard(&text);
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn reload(&mut self) {
        self.entries = self.store.list();
    }

    fn selected_entry(&self) -> Option<&Entry> {
        self.selected.and_then(|id| self.entries.iter().find(|e| e.config.id == id))
    }

    /// The machines run in this process (their CUBE device and screen do), so closing the
    /// window ends them. The first close is refused with a warning; a second one within ten
    /// seconds turns them off.
    fn should_close(&mut self, cx: &mut Context<Self>) -> bool {
        let running = self.running.values().filter(|r| !r.machine.is_stopped()).count();
        if running == 0 {
            return true;
        }
        if self.close_refused.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            for r in self.running.values() {
                r.machine.force_off();
            }
            return true;
        }
        self.close_refused = Some(std::time::Instant::now());
        let what = if running == 1 { "A machine is".to_owned() } else { format!("{running} machines are") };
        self.say(format!("{what} running. Shut it down first, or close the window again to turn it off."), true);
        cx.notify();
        false
    }

    fn say(&mut self, text: impl Into<SharedString>, error: bool) {
        self.message = Some((text.into(), error));
    }

    /// Changes a stopped machine's configuration and saves it.
    fn edit(&mut self, id: Uuid, cx: &mut Context<Self>, f: impl FnOnce(&mut VmConfig)) {
        if self.running.contains_key(&id) {
            return;
        }
        let Some(entry) = self.entries.iter().find(|e| e.config.id == id) else { return };
        let mut config = entry.config.clone();
        f(&mut config);
        match self.store.save(&config) {
            Ok(_) => {
                self.reload();
                self.message = None;
            }
            Err(e) => self.say(e.to_string(), true),
        }
        cx.notify();
    }

    fn start(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.iter().find(|e| e.config.id == id).cloned() else { return };
        if self.starting.contains(&id) || self.running.contains_key(&id) {
            return;
        }
        self.starting.push(id);
        self.say(format!("Starting {}…", entry.config.name), false);
        let install = self.install.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { Machine::start(entry, &install) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.starting.retain(|x| *x != id);
                match result {
                    Ok((machine, events)) => {
                        let console = cx.new(|cx| ConsoleView::new(machine.clone(), cx));
                        this.running.insert(id, Running { machine, events, console, paused: false });
                        this.message = None;
                        if this.selected == Some(id) {
                            this.page = Page::Console;
                            let focus = this.running[&id].console.read(cx).focus_handle(cx);
                            window.focus(&focus, cx);
                        }
                    }
                    Err(e) => this.say(format!("Cannot start: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Runs a control action on a machine off the UI thread.
    fn control(&mut self, id: Uuid, cx: &mut Context<Self>, f: impl FnOnce(&Machine) -> Result<(), String> + Send + 'static) {
        let Some(r) = self.running.get(&id) else { return };
        let machine = r.machine.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { f(&machine) }).await;
            if let Err(e) = result {
                let _ = this.update(cx, |this, cx| {
                    this.say(e, true);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn create_vm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.form.name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            self.say("Give the machine a name.", true);
            return;
        }
        let iso = self.form.iso.read(cx).text().trim().to_owned();
        let mut config = VmConfig::new(&name, self.form.os);
        config.cpu.vcpus = self.form.vcpus;
        config.memory.size_mib = self.form.memory_gib * 1024;
        config.disks.push(Disk {
            path: "disk0.qcow2".into(),
            format: DiskFormat::Qcow2,
            bus: if self.form.os == GuestOs::Windows { DiskBus::Nvme } else { DiskBus::Virtio },
            cache: DiskCache::None,
            discard: true,
            readonly: false,
            queues: 0,
        });
        if !iso.is_empty() {
            config.cdroms.push(iso.into());
        }
        let qemu_major = self.hw.caps.qemu.as_ref().and_then(|(_, v)| v.split('.').next()?.parse::<u32>().ok());
        if !self.hw.caps.qemu_features.virgl && config.gpu.mode == GpuMode::Virtio3d {
            // This QEMU was built without virglrenderer: 3D would not start.
            config.gpu.mode = GpuMode::Basic;
            config.gpu.venus = false;
        } else if qemu_major.is_some_and(|major| major < 9) {
            // QEMU before 9.0 has no virtio-gpu Venus.
            config.gpu.venus = false;
        }
        let dir = match self.store.save(&config) {
            Ok(d) => d,
            Err(e) => {
                self.say(e.to_string(), true);
                return;
            }
        };
        let disk_gib = self.form.disk_gib;
        let id = config.id;
        self.say(format!("Creating {name}…"), false);
        cx.spawn_in(window, async move |this, cx| {
            let result =
                cx.background_executor().spawn(async move { vcube_vmm::machine::create_disk(&dir.join("disk0.qcow2"), disk_gib, DiskFormat::Qcow2) }).await;
            let _ = this.update(cx, |this, cx| {
                this.reload();
                this.selected = Some(id);
                this.page = Page::Details;
                match result {
                    Ok(()) => this.message = None,
                    Err(e) => this.say(format!("The machine was created, but its disk was not: {e}"), true),
                }
                this.form.name.update(cx, |t, cx| t.set_text("", cx));
                this.form.iso.update(cx, |t, cx| t.set_text("", cx));
                cx.notify();
            });
        })
        .detach();
    }

    // Rendering.

    fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let caps = &self.hw.caps;
        let items: Vec<AnyElement> = self
            .entries
            .iter()
            .map(|e| {
                let id = e.config.id;
                let selected = self.selected == Some(id);
                let state = if self.running.get(&id).is_some_and(|r| r.paused) {
                    Some(("paused", theme::warn()))
                } else if self.running.contains_key(&id) {
                    Some(("running", theme::ok()))
                } else if self.starting.contains(&id) {
                    Some(("starting", theme::warn()))
                } else {
                    None
                };
                div()
                    .id(SharedString::from(format!("vm-{id}")))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(theme::hover()))
                    .hover(|s| s.bg(theme::hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = Some(id);
                        this.confirm_delete = None;
                        this.page = if this.running.contains_key(&id) { Page::Console } else { Page::Details };
                        cx.notify();
                    }))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_sm().text_color(theme::text()).child(e.config.name.clone()))
                            .children(state.map(|(t, c)| badge(t, c))),
                    )
                    .child(div().text_xs().text_color(theme::text_muted()).child(format!(
                        "{} · {} vCPU · {}",
                        match e.config.os {
                            GuestOs::Linux => "Linux",
                            GuestOs::Windows => "Windows",
                            GuestOs::Other => "Other",
                        },
                        e.config.cpu.vcpus,
                        gib(e.config.memory.size_mib)
                    )))
                    .into_any_element()
            })
            .collect();
        let check = |ok: bool, text: &str| {
            div().text_xs().text_color(if ok { theme::text_muted() } else { theme::danger() }).child(format!("{} {text}", if ok { "✓" } else { "✗" }))
        };
        div()
            .w(px(260.))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme::sidebar())
            .border_r_1()
            .border_color(theme::border())
            .child(div().px_4().pt_4().pb_2().text_lg().font_weight(gpui::FontWeight::BOLD).text_color(theme::text()).child("VirtualCUBE"))
            .child(div().px_3().pb_2().child(button(
                "new-vm",
                "+ New machine",
                true,
                cx.listener(|this, _, window, cx| {
                    this.page = Page::NewVm;
                    let focus = this.form.name.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                    cx.notify();
                }),
            )))
            .child(div().id("vm-list").flex_1().overflow_y_scroll().px_2().flex().flex_col().gap_1().children(items))
            .child(
                div()
                    .p_3()
                    .border_t_1()
                    .border_color(theme::border())
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(check(caps.kvm, "KVM"))
                    .child(check(caps.iommu, "IOMMU (PCI passthrough)"))
                    .child(check(caps.qemu.is_some(), &caps.qemu.as_ref().map(|(_, v)| format!("QEMU {v}")).unwrap_or_else(|| "QEMU".into())))
                    .child(check(caps.passt.is_some(), "passt (user networking)"))
                    .child(check(caps.swtpm.is_some(), "swtpm (TPM)"))
                    .child(check(caps.vhost_net, "vhost-net"))
                    .child(check(caps.qemu_features.virgl, "virglrenderer (3D graphics)"))
                    .child(div().text_xs().text_color(theme::text_muted()).child(format!(
                        "{} CPUs · {} · huge pages {}/{}",
                        caps.cpus,
                        gib(caps.memory_mib),
                        caps.hugepages.0,
                        caps.hugepages.1
                    ))),
            )
    }

    fn render_toolbar(&mut self, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement {
        let id = entry.config.id;
        let running = self.running.get(&id);
        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(theme::border())
            .bg(theme::sidebar())
            .child(div().flex_1().text_color(theme::text()).font_weight(gpui::FontWeight::SEMIBOLD).child(entry.config.name.clone()));
        match running {
            Some(r) => {
                let paused = r.paused;
                bar = bar
                    .child(segmented(
                        "page",
                        &[(Page::Console, "Screen"), (Page::Details, "Details")],
                        if self.page == Page::Console { Page::Console } else { Page::Details },
                        true,
                        {
                            let this = cx.entity();
                            move |p, _, cx| {
                                this.update(cx, |this, cx| {
                                    this.page = p;
                                    cx.notify();
                                })
                            }
                        },
                    ))
                    .child(button(
                        "pause",
                        if paused { "Resume" } else { "Pause" },
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.control(id, cx, move |m| if paused { m.resume() } else { m.pause() }.map_err(|e| e.to_string()))
                        }),
                    ))
                    .child(button("reset", "Reset", false, cx.listener(move |this, _, _, cx| this.control(id, cx, |m| m.reset().map_err(|e| e.to_string())))))
                    .child(button(
                        "shutdown",
                        "Shut down",
                        false,
                        cx.listener(move |this, _, _, cx| this.control(id, cx, |m| m.shutdown().map_err(|e| e.to_string()))),
                    ))
                    .child(button(
                        "off",
                        "Turn off",
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.control(id, cx, |m| {
                                m.force_off();
                                Ok(())
                            })
                        }),
                    ));
            }
            None if self.starting.contains(&id) => bar = bar.child(button_disabled("Starting…")),
            None => bar = bar.child(button("start", "Start", true, cx.listener(move |this, _, window, cx| this.start(id, window, cx)))),
        }
        bar
    }

    fn render_details(&mut self, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement {
        let c = entry.config.clone();
        let id = c.id;
        let running = self.running.get(&id).map(|r| r.machine.clone());
        let editable = running.is_none() && !self.starting.contains(&id);
        let mut sections: Vec<AnyElement> = Vec::new();

        // The guest, as its agent reports it.
        if let Some(m) = &running {
            let g = m.guest.lock().clone();
            let items = if g.connected {
                vec![
                    fact("Agent", if g.software.is_empty() { "connected".to_owned() } else { g.software.clone() }),
                    fact("System", format!("{} ({})", g.os_name, g.kernel)),
                    fact("Host name", g.hostname.clone()),
                    fact("Addresses", if g.addresses.is_empty() { "none".into() } else { g.addresses.replace(',', ", ") }),
                    fact("GPU", if g.gpu_renderer.is_empty() { "unknown".into() } else { g.gpu_renderer.clone() }),
                    fact("GPU APIs", api_names(g.gpu_apis)),
                ]
            } else if c.cube.enabled {
                vec![
                    div()
                        .text_sm()
                        .text_color(theme::text_muted())
                        .child("The guest agent has not connected yet. Install it from the VirtualCUBE Guest Tools CD in the guest.")
                        .into_any_element(),
                ]
            } else {
                vec![div().text_sm().text_color(theme::text_muted()).child("The CUBE device is off for this machine.").into_any_element()]
            };
            sections.push(section("Guest", items).into_any_element());
        }

        // Processor and memory.
        let max_cpus = self.hw.caps.cpus.max(1);
        let max_mem = (self.hw.caps.memory_mib / 1024).max(1);
        let cpus = c.cpu.vcpus;
        let mem = c.memory.size_mib / 1024;
        sections.push(
            section(
                "Processor and memory",
                [
                    stepper(
                        "cpus",
                        "Virtual CPUs",
                        format!("{cpus}"),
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
                    )
                    .into_any_element(),
                    stepper(
                        "mem",
                        "Memory",
                        format!("{mem} GiB"),
                        editable,
                        cx.listener(move |this, _, _, cx| {
                            this.edit(id, cx, |c| c.memory.size_mib = (c.memory.size_mib / 1024).saturating_sub(1).max(1) * 1024)
                        }),
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.memory.size_mib = ((c.memory.size_mib / 1024) + 1).min(max_mem) * 1024)),
                    )
                    .into_any_element(),
                    toggle(
                        "hugepages",
                        "Huge pages (faster memory; reserve them first)",
                        c.memory.hugepages,
                        editable,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.memory.hugepages = !c.memory.hugepages)),
                    )
                    .into_any_element(),
                    toggle(
                        "prealloc",
                        "Allocate all memory at start",
                        c.memory.prealloc,
                        editable,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.memory.prealloc = !c.memory.prealloc)),
                    )
                    .into_any_element(),
                    toggle(
                        "pin",
                        "Pin virtual CPUs to host CPUs",
                        !c.cpu.pin.is_empty(),
                        editable,
                        cx.listener(move |this, _, _, cx| {
                            this.edit(id, cx, |c| {
                                if c.cpu.pin.is_empty() {
                                    // The last CPUs of the host, leaving the first ones to it.
                                    let first = max_cpus.saturating_sub(c.cpu.vcpus);
                                    c.cpu.pin = (first..first + c.cpu.vcpus).collect();
                                } else {
                                    c.cpu.pin.clear();
                                }
                            })
                        }),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        );

        // Graphics and display.
        let gpu_mode = c.gpu.mode;
        sections.push(
            section(
                "Graphics",
                [
                    row("GPU")
                        .child(segmented(
                            "gpu",
                            &[(GpuMode::Basic, "Basic"), (GpuMode::Virtio3d, "3D (virtio-gpu)"), (GpuMode::Passthrough, "Passthrough")],
                            gpu_mode,
                            editable,
                            {
                                let this = cx.entity();
                                move |mode, _, cx| this.update(cx, |this, cx| this.edit(id, cx, |c| c.gpu.mode = mode))
                            },
                        ))
                        .into_any_element(),
                    toggle(
                        "venus",
                        "Vulkan (Venus); OpenGL and OpenCL through Mesa",
                        c.gpu.venus,
                        editable && gpu_mode == GpuMode::Virtio3d,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.gpu.venus = !c.gpu.venus)),
                    )
                    .into_any_element(),
                    row("Screen")
                        .child(segmented(
                            "display",
                            &[(DisplayMode::Integrated, "In this window"), (DisplayMode::Window, "QEMU window"), (DisplayMode::None, "None")],
                            c.display.mode,
                            editable,
                            {
                                let this = cx.entity();
                                move |mode, _, cx| this.update(cx, |this, cx| this.edit(id, cx, |c| c.display.mode = mode))
                            },
                        ))
                        .into_any_element(),
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(match gpu_mode {
                            GpuMode::Basic => "A plain framebuffer every guest can drive.",
                            GpuMode::Virtio3d => "The host GPU renders for the guest through virglrenderer: OpenGL, Vulkan (Venus), OpenCL (Rusticl) in Linux guests.",
                            GpuMode::Passthrough => {
                                "A host GPU (or an SR-IOV virtual function) below becomes the guest's own, with every API of its driver: Direct3D, Vulkan, OpenCL, HIP/ROCm, CUDA. The guest agent shows its screen here."
                            }
                        })
                        .into_any_element(),
                ],
            )
            .into_any_element(),
        );

        // Devices.
        let mut devices = vec![
            row("Network")
                .child(segmented(
                    "net",
                    &[(0u8, "User (NAT)"), (1, "Bridge virbr0")],
                    match c.network.first().map(|n| &n.mode) {
                        Some(NetMode::Bridge { .. }) => 1,
                        _ => 0,
                    },
                    editable && !c.network.is_empty(),
                    {
                        let this = cx.entity();
                        move |v, _, cx| {
                            this.update(cx, |this, cx| {
                                this.edit(id, cx, |c| {
                                    if let Some(n) = c.network.first_mut() {
                                        n.mode = if v == 1 { NetMode::Bridge { bridge: "virbr0".into() } } else { NetMode::User };
                                    }
                                })
                            })
                        }
                    },
                ))
                .into_any_element(),
            toggle("audio", "Sound", c.audio.enabled, editable, cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.audio.enabled = !c.audio.enabled)))
                .into_any_element(),
            toggle(
                "mic",
                "Microphone",
                c.audio.microphone,
                editable && c.audio.enabled,
                cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.audio.microphone = !c.audio.microphone)),
            )
            .into_any_element(),
            toggle("tpm", "TPM 2.0", c.firmware.tpm, editable, cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.firmware.tpm = !c.firmware.tpm)))
                .into_any_element(),
            toggle(
                "sb",
                "Secure Boot",
                c.firmware.secure_boot,
                editable && c.firmware.kind == FirmwareKind::Uefi,
                cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.firmware.secure_boot = !c.firmware.secure_boot)),
            )
            .into_any_element(),
        ];
        let mut camera_choices: Vec<(Option<std::path::PathBuf>, String)> = vec![(None, "None".into())];
        camera_choices.extend(self.hw.cameras.iter().map(|cam| (Some(cam.path.clone()), cam.name.clone())));
        devices.push(
            row("Camera (through CUBE)")
                .child(div().flex().flex_wrap().gap_1().children(camera_choices.into_iter().enumerate().map(|(i, (path, name))| {
                    let selected = c.camera.device == path;
                    div()
                        .id(SharedString::from(format!("cam-{i}")))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_sm()
                        .border_1()
                        .border_color(if selected { theme::accent() } else { theme::border() })
                        .text_color(theme::text())
                        .when(editable, |d| {
                            d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                                let path = path.clone();
                                this.edit(id, cx, move |c| {
                                    c.camera.device = path;
                                    if c.camera.width == 0 {
                                        c.camera.width = 1280;
                                        c.camera.height = 720;
                                        c.camera.fps = 30;
                                    }
                                })
                            }))
                        })
                        .child(name)
                })))
                .into_any_element(),
        );
        sections.push(section("Devices", devices).into_any_element());

        // CUBE.
        sections.push(
            section(
                "CUBE device and guest agent",
                [
                    toggle(
                        "cube",
                        "CUBE device",
                        c.cube.enabled,
                        editable,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.enabled = !c.cube.enabled)),
                    )
                    .into_any_element(),
                    toggle(
                        "clip",
                        "Share the clipboard",
                        c.cube.clipboard,
                        editable && c.cube.enabled,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.clipboard = !c.cube.clipboard)),
                    )
                    .into_any_element(),
                    toggle(
                        "time",
                        "Keep the guest's clock in step",
                        c.cube.time_sync,
                        editable && c.cube.enabled,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.time_sync = !c.cube.time_sync)),
                    )
                    .into_any_element(),
                    toggle(
                        "resize",
                        "Resize the guest's screen with the window",
                        c.cube.auto_resize,
                        editable,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.auto_resize = !c.cube.auto_resize)),
                    )
                    .into_any_element(),
                    toggle(
                        "tools",
                        if self.install.tools_iso.is_some() { "Attach the Guest Tools CD" } else { "Attach the Guest Tools CD (not installed on this host)" },
                        c.cube.tools_iso,
                        editable && c.cube.enabled,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.tools_iso = !c.cube.tools_iso)),
                    )
                    .into_any_element(),
                    stepper(
                        "shm",
                        "Shared memory",
                        format!("{} MiB", c.cube.shm_mib),
                        editable && c.cube.enabled,
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.shm_mib = (c.cube.shm_mib / 2).max(16))),
                        cx.listener(move |this, _, _, cx| this.edit(id, cx, |c| c.cube.shm_mib = (c.cube.shm_mib * 2).min(1024))),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        );

        // PCI passthrough.
        let candidates: Vec<&host::pci::PciDevice> =
            self.hw.pci.iter().filter(|d| matches!(d.class >> 16, 0x01 | 0x02 | 0x03 | 0x04 | 0x0c | 0x12)).filter(|d| d.class >> 8 != 0x0c05).collect();
        let pci_rows: Vec<AnyElement> = if !self.hw.caps.iommu {
            vec![
                div()
                    .text_sm()
                    .text_color(theme::text_muted())
                    .child("The IOMMU is off: enable VT-d / AMD-Vi in the firmware and boot with intel_iommu=on or amd_iommu=on.")
                    .into_any_element(),
            ]
        } else {
            candidates
                .iter()
                .map(|d| {
                    let addr = d.address.to_string();
                    let on = c.passthrough.pci.iter().any(|p| p.address == addr);
                    let label = format!(
                        "{}  {}{}  [group {}, {}]",
                        addr,
                        d.display_name(),
                        if d.physfn.is_some() { " (SR-IOV VF)" } else { "" },
                        d.iommu_group.map(|g| g.to_string()).unwrap_or_else(|| "-".into()),
                        d.driver.clone().unwrap_or_else(|| "no driver".into())
                    );
                    toggle(
                        SharedString::from(format!("pci-{addr}")),
                        label,
                        on,
                        editable,
                        cx.listener(move |this, _, _, cx| {
                            let addr = addr.clone();
                            this.edit(id, cx, move |c| {
                                if let Some(i) = c.passthrough.pci.iter().position(|p| p.address == addr) {
                                    c.passthrough.pci.remove(i);
                                } else {
                                    c.passthrough.pci.push(PciPassthrough { address: addr, rom: None, primary: false });
                                }
                                if c.passthrough.pci.is_empty() && c.gpu.mode == GpuMode::Passthrough {
                                    c.gpu.mode = GpuMode::Basic;
                                }
                            })
                        }),
                    )
                    .into_any_element()
                })
                .collect()
        };
        sections.push(section("PCI passthrough (VFIO)", pci_rows).into_any_element());

        // USB passthrough; live while running.
        let usb_rows: Vec<AnyElement> = self
            .hw
            .usb
            .iter()
            .map(|d| {
                let dev_id = d.id();
                let (vendor, product) = (d.vendor, d.product);
                let on = c.passthrough.usb.iter().any(|u| u.id.as_deref() == Some(dev_id.as_str()));
                let label = format!("{}  {}  (bus {} port {})", dev_id, d.display_name(), d.bus, d.port);
                let name = d.display_name();
                let live = running.clone();
                toggle(
                    SharedString::from(format!("usb-{}-{}", d.bus, d.port)),
                    label,
                    on,
                    true,
                    cx.listener(move |this, _, _, cx| {
                        let qom_id = format!("usb-{vendor:04x}-{product:04x}");
                        if let Some(m) = &live {
                            let result = if on { m.detach_usb(&qom_id) } else { m.attach_usb(&qom_id, vendor, product) };
                            if let Err(e) = result {
                                this.say(format!("USB: {e}"), true);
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
                                this.say(e.to_string(), true);
                            }
                        }
                        cx.notify();
                    }),
                )
                .into_any_element()
            })
            .collect();
        sections.push(section("USB passthrough", usb_rows).into_any_element());

        // Storage, and removal.
        let mut storage: Vec<AnyElement> =
            c.disks.iter().map(|d| fact("Disk", format!("{} ({:?}, {:?})", d.path.display(), d.format, d.bus).to_lowercase())).collect();
        storage.extend(c.cdroms.iter().map(|p| fact("CD/DVD", p.display().to_string())));
        storage.push(fact("Folder", entry.dir.display().to_string()));
        if editable {
            let confirming = self.confirm_delete == Some(id);
            storage.push(
                div()
                    .pt_2()
                    .child(button(
                        "delete",
                        if confirming { "Click again to delete this machine and its disks" } else { "Delete machine…" },
                        false,
                        cx.listener(move |this, _, _, cx| {
                            if this.confirm_delete == Some(id) {
                                match this.store.delete(id) {
                                    Ok(()) => {
                                        this.reload();
                                        this.selected = this.entries.first().map(|e| e.config.id);
                                    }
                                    Err(e) => this.say(e.to_string(), true),
                                }
                                this.confirm_delete = None;
                            } else {
                                this.confirm_delete = Some(id);
                            }
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            );
        }
        sections.push(section("Storage", storage).into_any_element());

        div().id("details").size_full().overflow_y_scroll().p_4().flex().flex_col().gap_3().children(sections)
    }

    fn render_new_vm(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let f = &self.form;
        let max_cpus = self.hw.caps.cpus.max(1);
        let max_mem = (self.hw.caps.memory_mib / 1024).max(1);
        div()
            .id("new")
            .size_full()
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .gap_3()
            .max_w(px(720.))
            .child(div().text_xl().text_color(theme::text()).child("New machine"))
            .child(section(
                "Machine",
                [
                    row("Name").child(div().flex_1().child(f.name.clone())).into_any_element(),
                    row("System")
                        .child(segmented("os", &[(GuestOs::Linux, "Linux"), (GuestOs::Windows, "Windows"), (GuestOs::Other, "Other")], f.os, true, {
                            let this = cx.entity();
                            move |os, _, cx| {
                                this.update(cx, |this, cx| {
                                    this.form.os = os;
                                    cx.notify()
                                })
                            }
                        }))
                        .into_any_element(),
                    row("Installer ISO").child(div().flex_1().child(f.iso.clone())).into_any_element(),
                    stepper(
                        "new-cpus",
                        "Virtual CPUs",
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
                    )
                    .into_any_element(),
                    stepper(
                        "new-mem",
                        "Memory",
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
                    )
                    .into_any_element(),
                    stepper(
                        "new-disk",
                        "Disk",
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
                    )
                    .into_any_element(),
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(match f.os {
                            GuestOs::Windows => {
                                "Windows: UEFI with Secure Boot, TPM 2.0, an NVMe disk and an e1000e network card, which its installer can use without drivers."
                            }
                            _ => "Linux: virtio disk and network, virtio-gpu with 3D and Vulkan, virtio-sound.",
                        })
                        .into_any_element(),
                    div()
                        .flex()
                        .gap_2()
                        .pt_2()
                        .child(button("create", "Create", true, cx.listener(|this, _, window, cx| this.create_vm(window, cx))))
                        .child(button(
                            "cancel",
                            "Cancel",
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.page = Page::Details;
                                cx.notify()
                            }),
                        ))
                        .into_any_element(),
                ],
            ))
    }
}

impl Render for VirtualCube {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = self.render_sidebar(cx).into_any_element();
        let main: AnyElement = match (self.page, self.selected_entry().cloned()) {
            (Page::NewVm, _) => self.render_new_vm(cx).into_any_element(),
            (page, Some(entry)) => {
                let toolbar = self.render_toolbar(&entry, cx).into_any_element();
                let body = match (page, self.running.get(&entry.config.id)) {
                    (Page::Console, Some(r)) => r.console.clone().into_any_element(),
                    _ => self.render_details(&entry, cx).into_any_element(),
                };
                div().size_full().flex().flex_col().child(toolbar).child(div().flex_1().min_h_0().child(body)).into_any_element()
            }
            (_, None) => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(theme::text_muted())
                .child("No machines yet.")
                .child(button(
                    "first",
                    "Create one",
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.page = Page::NewVm;
                        cx.notify()
                    }),
                ))
                .into_any_element(),
        };
        let message = self.message.clone().map(|(text, error)| {
            div()
                .id("message")
                .absolute()
                .bottom_4()
                .right_4()
                .max_w(px(560.))
                .p_3()
                .rounded_md()
                .bg(theme::panel())
                .border_1()
                .border_color(if error { theme::danger() } else { theme::border() })
                .text_sm()
                .text_color(theme::text())
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.message = None;
                    cx.notify()
                }))
                .child(text)
        });
        div()
            .size_full()
            .relative()
            .flex()
            .bg(theme::bg())
            .text_color(theme::text())
            .font_family(".SystemUIFont")
            .child(sidebar)
            .child(div().flex_1().h_full().min_w_0().child(main))
            .children(message)
    }
}
