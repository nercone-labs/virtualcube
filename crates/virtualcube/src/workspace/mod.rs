//! The window, laid out like Zed's: a title bar, the machines in a dock on the left, tabs in
//! the middle (a machine's screen, its settings, the host), and a status bar.
//!
//! The workspace owns all state: the machines in the store, those running, the host's
//! hardware. The views in the submodules are methods that render parts of it.

mod frame;
mod host_view;
mod new_machine;
mod palette;
mod settings;
mod sidebar;
mod status_bar;
mod tabs;
mod title_bar;

use crate::actions::*;
use crate::console::ConsoleView;
use crate::text_input::TextInput;
use crate::ui::{Severity, theme};
use gpui::{ClipboardItem, Context, Entity, FocusHandle, Focusable, SharedString, Task, Window, div, prelude::*};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;
use vcube_core::config::*;
use vcube_core::host::{self, HostCapabilities, vr::VrHardware};
use vcube_core::store::{Entry, Store};
use vcube_vmm::{Install, Machine, MachineEvent};

pub use settings::SettingsPage;
pub use tabs::Tab;

/// A machine that runs in this process.
pub struct Running {
    pub machine: Arc<Machine>,
    events: crossbeam_channel::Receiver<MachineEvent>,
    pub console: Entity<ConsoleView>,
    pub paused: bool,
    pub started: Instant,
    /// Its screen in a VR headset, when shown there.
    pub headset: Option<vcube_xr::Viewer>,
}

/// What the host has, read at start and on demand (Rescan).
pub struct Hardware {
    pub caps: HostCapabilities,
    pub pci: Vec<host::pci::PciDevice>,
    pub usb: Vec<host::usb::UsbDevice>,
    pub cameras: Vec<host::media::Camera>,
    pub render_nodes: Vec<host::media::RenderNode>,
    pub vr: VrHardware,
    pub xr_runtime: Option<vcube_xr::RuntimeInfo>,
    pub firmwares: usize,
}

impl Hardware {
    fn scan() -> Self {
        let caps = HostCapabilities::detect();
        let usb = host::usb::list();
        let qemu = caps.qemu.as_ref().map(|(p, _)| p.as_path());
        let firmwares = host::firmware::list(&host::firmware::descriptor_dirs(qemu), caps.arch).len();
        Self {
            vr: VrHardware::scan(&usb),
            pci: host::pci::list(),
            cameras: host::media::cameras(),
            render_nodes: host::media::render_nodes(),
            xr_runtime: vcube_xr::active_runtime(),
            firmwares,
            usb,
            caps,
        }
    }
}

/// A notification in the corner, like Zed's toasts.
pub struct Toast {
    id: u64,
    text: SharedString,
    severity: Severity,
    at: Instant,
}

pub struct NewMachineForm {
    pub name: Entity<TextInput>,
    pub iso: Entity<TextInput>,
    pub os: GuestOs,
    pub vcpus: u32,
    pub memory_gib: u64,
    pub disk_gib: u64,
}

pub struct Workspace {
    focus: FocusHandle,
    store: Store,
    pub entries: Vec<Entry>,
    pub running: HashMap<Uuid, Running>,
    pub starting: HashSet<Uuid>,
    pub hw: Hardware,
    install: Arc<Install>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub sidebar_open: bool,
    /// The active tab fills the window (Zed's zoom).
    pub zoomed: bool,
    pub settings_page: HashMap<Uuid, SettingsPage>,
    pub form: NewMachineForm,
    palette: Option<palette::Palette>,
    toasts: Vec<Toast>,
    next_toast: u64,
    pub confirm_delete: Option<Uuid>,
    host_clipboard: String,
    /// When closing the window was refused because machines run: closing again soon after
    /// turns them off.
    close_refused: Option<Instant>,
    _poll: Task<()>,
}

pub fn gib(mib: u64) -> String {
    if mib.is_multiple_of(1024) { format!("{} GiB", mib / 1024) } else { format!("{:.1} GiB", mib as f64 / 1024.0) }
}

pub fn os_name(os: GuestOs) -> &'static str {
    match os {
        GuestOs::Linux => "Linux",
        GuestOs::Windows => "Windows",
        GuestOs::Other => "Other",
    }
}

/// A machine's state, for indicators and labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    Starting,
    Running,
    Paused,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Starting => "Starting",
            Self::Running => "Running",
            Self::Paused => "Paused",
        }
    }

    pub fn color(self) -> gpui::Hsla {
        match self {
            Self::Off => theme::text_placeholder(),
            Self::Starting | Self::Paused => theme::warning(),
            Self::Running => theme::success(),
        }
    }
}

/// The guest's screen as the headset viewer reads it: whichever display the machine has
/// now (QEMU's, or the one the guest agent's capture creates on its first frame).
struct MachineFrames(Arc<Machine>);

impl vcube_xr::FrameSource for MachineFrames {
    fn generation(&self) -> u64 {
        self.0.display.lock().as_ref().map(|d| d.generation.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(0)
    }

    fn with_frame(&self, f: &mut dyn FnMut(u32, u32, &[u8])) {
        let display = self.0.display.lock().clone();
        if let Some(d) = display {
            vcube_xr::FrameSource::with_frame(&*d, f);
        }
    }
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| this.update(cx, |this, cx| this.should_close(cx)).unwrap_or(true));
        let store = Store::user().unwrap_or_else(|_| Store::at("virtualcube-machines"));
        let entries = store.list();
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
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut tabs = vec![Tab::Welcome];
        if let Some(first) = entries.first() {
            tabs.push(Tab::Settings(first.config.id));
        }
        let active = tabs.len() - 1;
        Self {
            focus,
            store,
            entries,
            running: HashMap::new(),
            starting: HashSet::new(),
            hw: Hardware::scan(),
            install: Arc::new(Install::detect()),
            tabs,
            active,
            sidebar_open: true,
            zoomed: false,
            settings_page: HashMap::new(),
            form: NewMachineForm {
                name: cx.new(|cx| TextInput::new(cx, "Name", "")),
                iso: cx.new(|cx| TextInput::new(cx, "/path/to/installer.iso (optional)", "")),
                os: GuestOs::Linux,
                vcpus: 4,
                memory_gib: 8,
                disk_gib: 64,
            },
            palette: None,
            toasts: Vec::new(),
            next_toast: 0,
            confirm_delete: None,
            host_clipboard: String::new(),
            close_refused: None,
            _poll: poll,
        }
    }

    fn poll(&mut self, sync_clipboard: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let mut stopped = Vec::new();
        let mut changed = false;
        let mut notices = Vec::new();
        for (id, r) in &mut self.running {
            for ev in r.events.try_iter() {
                changed = true;
                match ev {
                    MachineEvent::Stopped { error } => {
                        if let Some(e) = error {
                            notices.push((e, Severity::Error));
                        }
                        stopped.push(*id);
                    }
                    MachineEvent::Paused => r.paused = true,
                    MachineEvent::Running => r.paused = false,
                    MachineEvent::Clipboard(text) => {
                        self.host_clipboard = text.clone();
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    MachineEvent::Notice(text) => notices.push((format!("{}: {text}", r.machine.entry.config.name), Severity::Warning)),
                    MachineEvent::GuestChanged => {}
                }
            }
            if let Some(v) = &r.headset
                && let vcube_xr::ViewerState::Stopped { error } = v.state()
            {
                if let Some(e) = error {
                    notices.push((format!("Headset: {e}"), Severity::Error));
                }
                r.headset = None;
                changed = true;
            }
        }
        for (text, severity) in notices {
            self.notify(text, severity);
        }
        for id in stopped {
            self.running.remove(&id);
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
        // Toasts go after a while, errors after longer.
        let before = self.toasts.len();
        self.toasts.retain(|t| {
            t.at.elapsed()
                < match t.severity {
                    Severity::Error => Duration::from_secs(20),
                    Severity::Warning => Duration::from_secs(15),
                    _ => Duration::from_secs(8),
                }
        });
        changed |= before != self.toasts.len();
        if changed {
            cx.notify();
        }
    }

    pub fn notify(&mut self, text: impl Into<SharedString>, severity: Severity) {
        self.next_toast += 1;
        self.toasts.push(Toast { id: self.next_toast, text: text.into(), severity, at: Instant::now() });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn reload(&mut self) {
        self.entries = self.store.list();
    }

    pub fn entry(&self, id: Uuid) -> Option<&Entry> {
        self.entries.iter().find(|e| e.config.id == id)
    }

    pub fn state(&self, id: Uuid) -> State {
        match self.running.get(&id) {
            Some(r) if r.paused => State::Paused,
            Some(_) => State::Running,
            None if self.starting.contains(&id) => State::Starting,
            None => State::Off,
        }
    }

    /// The machine the active tab is about, if any.
    pub fn active_machine(&self) -> Option<Uuid> {
        self.tabs.get(self.active).and_then(|t| t.machine())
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
        self.close_refused = Some(Instant::now());
        let what = if running == 1 { "A machine is".to_owned() } else { format!("{running} machines are") };
        self.notify(format!("{what} running. Shut it down first, or close the window again to turn it off."), Severity::Warning);
        cx.notify();
        false
    }

    // Tabs.

    /// Opens `tab`, or goes to it when it is open.
    pub fn open(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        match self.tabs.iter().position(|t| *t == tab) {
            Some(i) => self.active = i,
            None => {
                let at = (self.active + 1).min(self.tabs.len());
                self.tabs.insert(at, tab);
                self.active = at;
            }
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    pub fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        if self.active > index || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Gives the keyboard to what the active tab shows: a guest's screen, a form's first
    /// field, or the workspace.
    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.get(self.active) {
            Some(Tab::Screen(id)) if self.running.contains_key(id) => {
                let focus = self.running[id].console.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }
            Some(Tab::NewMachine) => {
                let focus = self.form.name.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }
            _ => window.focus(&self.focus, cx),
        }
    }

    /// Selects a machine: its screen when it runs, else its settings.
    pub fn select_machine(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let tab = if self.running.contains_key(&id) { Tab::Screen(id) } else { Tab::Settings(id) };
        self.open(tab, window, cx);
    }

    // Machines.

    /// Changes a stopped machine's configuration and saves it.
    pub fn edit(&mut self, id: Uuid, cx: &mut Context<Self>, f: impl FnOnce(&mut VmConfig)) {
        if self.running.contains_key(&id) || self.starting.contains(&id) {
            return;
        }
        let Some(entry) = self.entry(id) else { return };
        let mut config = entry.config.clone();
        f(&mut config);
        match self.store.save(&config) {
            Ok(_) => self.reload(),
            Err(e) => self.notify(e.to_string(), Severity::Error),
        }
        cx.notify();
    }

    pub fn start(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entry(id).cloned() else { return };
        if self.starting.contains(&id) || self.running.contains_key(&id) {
            return;
        }
        self.starting.insert(id);
        let install = self.install.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { Machine::start(entry, &install) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.starting.remove(&id);
                match result {
                    Ok((machine, events)) => {
                        let console = cx.new(|cx| ConsoleView::new(machine.clone(), cx));
                        let headset = machine.entry.config.vr.show_in_headset.then(|| Self::headset_viewer(&machine));
                        this.running.insert(id, Running { machine, events, console, paused: false, started: Instant::now(), headset });
                        // Its screen replaces its settings, where it was started from.
                        if let Some(i) = this.tabs.iter().position(|t| *t == Tab::Settings(id)) {
                            this.tabs[i] = Tab::Screen(id);
                        }
                        if this.active_machine() == Some(id) {
                            this.open(Tab::Screen(id), window, cx);
                        }
                    }
                    Err(e) => this.notify(format!("Cannot start: {e}"), Severity::Error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn headset_viewer(machine: &Arc<Machine>) -> vcube_xr::Viewer {
        let name = format!("VirtualCUBE: {}", machine.entry.config.name);
        vcube_xr::Viewer::start(Arc::new(MachineFrames(machine.clone())), &name, vcube_xr::ViewerOptions::default())
    }

    /// Shows a running machine's screen in the headset, or stops showing it.
    pub fn toggle_headset(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let Some(r) = self.running.get_mut(&id) else { return };
        match r.headset.take() {
            Some(v) => v.stop(),
            None => {
                if self.hw.xr_runtime.is_none() {
                    self.hw.xr_runtime = vcube_xr::active_runtime();
                }
                r.headset = Some(Self::headset_viewer(&r.machine));
            }
        }
        cx.notify();
    }

    /// Runs a control action on a machine off the UI thread.
    pub fn control(&mut self, id: Uuid, cx: &mut Context<Self>, f: impl FnOnce(&Machine) -> Result<(), String> + Send + 'static) {
        let Some(r) = self.running.get(&id) else { return };
        let machine = r.machine.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { f(&machine) }).await;
            if let Err(e) = result {
                let _ = this.update(cx, |this, cx| {
                    this.notify(e, Severity::Error);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn delete(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        match self.store.delete(id) {
            Ok(()) => {
                self.reload();
                let stale: Vec<usize> = self.tabs.iter().enumerate().filter(|(_, t)| t.machine() == Some(id)).map(|(i, _)| i).rev().collect();
                for i in stale {
                    self.close_tab(i, window, cx);
                }
            }
            Err(e) => self.notify(e.to_string(), Severity::Error),
        }
        self.confirm_delete = None;
        cx.notify();
    }

    fn create_machine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.form.name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            self.notify("Give the machine a name.", Severity::Warning);
            cx.notify();
            return;
        }
        let iso = self.form.iso.read(cx).text().trim().to_owned();
        let mut config = VmConfig::new(&name, self.form.os);
        config.cpu.vcpus = self.form.vcpus;
        config.memory.size_mib = self.form.memory_gib * 1024;
        config.disks.push(Disk {
            path: "disk0.qcow2".into(),
            format: DiskFormat::Qcow2,
            bus: if self.form.os == GuestOs::Linux { DiskBus::Virtio } else { DiskBus::Nvme },
            cache: DiskCache::None,
            discard: true,
            readonly: false,
            queues: 0,
        });
        if !iso.is_empty() {
            config.cdroms.push(iso.into());
        }
        // Saved as the host can run it, so the settings show what the machine will get.
        let qemu = self.hw.caps.qemu.as_ref().map(|(p, _)| p.clone());
        let firmwares = host::firmware::list(&host::firmware::descriptor_dirs(qemu.as_deref()), self.hw.caps.arch);
        let view = vcube_core::adapt::HostView { caps: &self.hw.caps, firmwares: &firmwares, render_node: !self.hw.render_nodes.is_empty(), usb: &[] };
        let adapted = vcube_core::adapt::adapt(&config, &view);
        let config = adapted.config;
        for n in adapted.notices {
            self.notify(n, Severity::Info);
        }
        let dir = match self.store.save(&config) {
            Ok(d) => d,
            Err(e) => {
                self.notify(e.to_string(), Severity::Error);
                cx.notify();
                return;
            }
        };
        let disk_gib = self.form.disk_gib;
        let id = config.id;
        cx.spawn_in(window, async move |this, cx| {
            let result =
                cx.background_executor().spawn(async move { vcube_vmm::machine::create_disk(&dir.join("disk0.qcow2"), disk_gib, DiskFormat::Qcow2) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.reload();
                if let Some(i) = this.tabs.iter().position(|t| *t == Tab::NewMachine) {
                    this.tabs[i] = Tab::Settings(id);
                    this.active = i;
                } else {
                    this.open(Tab::Settings(id), window, cx);
                }
                match result {
                    Ok(()) => this.notify(format!("Created {name}."), Severity::Success),
                    Err(e) => this.notify(format!("The machine was created, but its disk was not: {e}"), Severity::Error),
                }
                this.form.name.update(cx, |t, cx| t.set_text("", cx));
                this.form.iso.update(cx, |t, cx| t.set_text("", cx));
                this.focus_active(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        self.hw = Hardware::scan();
        self.notify("Rescanned the host's hardware.", Severity::Info);
        cx.notify();
    }

    // Actions.

    fn register_actions(&self, root: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        root.on_action(cx.listener(|this, _: &CommandPalette, window, cx| this.toggle_palette(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.sidebar_open = !this.sidebar_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleZoom, _, cx| {
                this.zoomed = !this.zoomed;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewMachine, window, cx| this.open(Tab::NewMachine, window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close_tab(this.active, window, cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                if !this.tabs.is_empty() {
                    this.active = (this.active + 1) % this.tabs.len();
                    this.focus_active(window, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                if !this.tabs.is_empty() {
                    this.active = (this.active + this.tabs.len() - 1) % this.tabs.len();
                    this.focus_active(window, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                if let Some(id) = this.active_machine().or_else(|| this.entries.first().map(|e| e.config.id)) {
                    this.open(Tab::Settings(id), window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenScreen, window, cx| {
                if let Some(id) = this.active_machine() {
                    this.open(Tab::Screen(id), window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenHost, window, cx| this.open(Tab::Host, window, cx)))
            .on_action(cx.listener(|this, _: &OpenWelcome, window, cx| this.open(Tab::Welcome, window, cx)))
            .on_action(cx.listener(|this, _: &StartMachine, window, cx| {
                if let Some(id) = this.active_machine() {
                    if this.running.contains_key(&id) {
                        this.open(Tab::Screen(id), window, cx);
                    } else {
                        this.start(id, window, cx);
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &ShutDownMachine, _, cx| {
                if let Some(id) = this.active_machine() {
                    this.control(id, cx, |m| m.shutdown().map_err(|e| e.to_string()));
                }
            }))
            .on_action(cx.listener(|this, _: &TurnOffMachine, _, cx| {
                if let Some(id) = this.active_machine() {
                    this.control(id, cx, |m| {
                        m.force_off();
                        Ok(())
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &PauseMachine, _, cx| {
                if let Some(id) = this.active_machine() {
                    let paused = this.running.get(&id).is_some_and(|r| r.paused);
                    this.control(id, cx, move |m| if paused { m.resume() } else { m.pause() }.map_err(|e| e.to_string()));
                }
            }))
            .on_action(cx.listener(|this, _: &ResetMachine, _, cx| {
                if let Some(id) = this.active_machine() {
                    this.control(id, cx, |m| m.reset().map_err(|e| e.to_string()));
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleHeadsetView, _, cx| {
                if let Some(id) = this.active_machine() {
                    this.toggle_headset(id, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Rescan, _, cx| this.rescan(cx)))
            .on_action(cx.listener(|this, _: &ReleaseKeyboard, window, cx| {
                window.focus(&this.focus, cx);
                this.notify("The keyboard is back with VirtualCUBE. Click the screen to give it to the guest again.", Severity::Info);
                cx.notify();
            }))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| window.toggle_fullscreen()))
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let zoomed = self.zoomed;
        let body = div().flex().flex_1().min_h_0().when(self.sidebar_open && !zoomed, |d| d.child(self.render_sidebar(cx))).child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .bg(theme::editor())
                .when(!zoomed, |d| d.child(self.render_tab_bar(cx)))
                .child(self.render_active_tab(window, cx)),
        );
        let root = div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::editor())
            .text_color(theme::text())
            .text_size(theme::ui_text())
            .font_family(".SystemUIFont")
            .child(self.render_title_bar(window, cx))
            .child(body)
            .when(!zoomed, |d| d.child(self.render_status_bar(window, cx)))
            .child(self.render_toasts(cx))
            .when_some(self.render_palette(cx), |d, p| d.child(p))
            .children(frame::resize_handles(window));
        self.register_actions(root, cx)
    }
}
