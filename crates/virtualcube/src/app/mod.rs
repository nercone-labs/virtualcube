//! The window and everything it knows: the machines in the store, those running, the host's
//! hardware, where the user is, and what is being asked of them.
//!
//! One [`Workspace`] entity holds the state; the views in the submodules are its methods,
//! except for a running machine's screen ([`screen::ScreenView`]), which redraws on its own at
//! the guest's frame rate. Nothing here polls: running machines wake the workspace through
//! their signals, and a one-second tick refreshes the figures that change by themselves
//! (usage, previews, the clipboard).

mod chrome;
mod file_picker;
mod host;
mod library;
mod machine;
mod new_machine;
mod overlays;
mod palette;
mod preferences;
pub mod screen;
mod settings;

use crate::actions::*;
use crate::i18n::{t, tf};
use crate::input;
use crate::prefs::{Prefs, Scaling};
use crate::ui::text_input::TextInputEvent;
use crate::ui::theme::{self, p};
use crate::ui::{Severity, TextInput};
use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable, RenderImage, SharedString, Subscription, Task, Window, div, prelude::*,
};
use overlays::{Dialog, Toast};
use screen::ScreenView;
use settings::SettingsPage;
use smallvec::SmallVec;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;
use vcube_core::config::*;
use vcube_core::host::{self as hosthw, HostCapabilities, vr::VrHardware};
use vcube_core::store::{Entry, Store};
use vcube_vmm::machine::{RunState, Usage};
use vcube_vmm::{Install, Machine, MachineEvent};

/// Where the user is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Library,
    Machine(Uuid, Pane),
    NewMachine,
    Host,
    Preferences,
}

/// The views of one machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Overview,
    Screen,
    Settings,
}

/// A machine that runs in this process.
pub struct Running {
    pub machine: Arc<Machine>,
    events: crossbeam_channel::Receiver<MachineEvent>,
    pub screen: Option<Entity<ScreenView>>,
    /// Its screen in a VR headset, when shown there.
    pub headset: Option<vcube_xr::Viewer>,
    pub usage: Usage,
    _watch: Task<()>,
}

/// What the host has, scanned off the interface's thread at start and on demand.
pub struct Hardware {
    pub caps: HostCapabilities,
    pub pci: Vec<hosthw::pci::PciDevice>,
    pub usb: Vec<hosthw::usb::UsbDevice>,
    pub cameras: Vec<hosthw::media::Camera>,
    pub render_nodes: Vec<hosthw::media::RenderNode>,
    pub vr: VrHardware,
    pub xr_runtime: Option<vcube_xr::RuntimeInfo>,
    pub firmwares: Vec<hosthw::firmware::UefiFirmware>,
}

impl Hardware {
    fn scan() -> Self {
        let caps = HostCapabilities::detect();
        let usb = hosthw::usb::list();
        let qemu = caps.qemu.as_ref().map(|(p, _)| p.as_path());
        let firmwares = hosthw::firmware::list(&hosthw::firmware::descriptor_dirs(qemu), caps.arch);
        Self {
            vr: VrHardware::scan(&usb),
            pci: hosthw::pci::list(),
            cameras: hosthw::media::cameras(),
            render_nodes: hosthw::media::render_nodes(),
            xr_runtime: vcube_xr::active_runtime(),
            firmwares,
            usb,
            caps,
        }
    }
}

/// A machine's state, for indicators and labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    Starting,
    Running,
    Paused,
    Stopping,
    /// Another VirtualCUBE runs it.
    Elsewhere,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => t("Off"),
            Self::Starting => t("Starting"),
            Self::Running => t("Running"),
            Self::Paused => t("Paused"),
            Self::Stopping => t("Shutting down"),
            Self::Elsewhere => t("Running elsewhere"),
        }
    }

    pub fn color(self) -> gpui::Hsla {
        let th = p();
        match self {
            Self::Off => th.text_faint,
            Self::Starting | Self::Stopping => th.info,
            Self::Paused => th.warning,
            Self::Running => th.success,
            Self::Elsewhere => th.text_muted,
        }
    }

    pub fn is_on(self) -> bool {
        matches!(self, Self::Running | Self::Paused | Self::Stopping)
    }
}

pub struct NewMachineForm {
    pub name: Entity<TextInput>,
    pub iso: Option<PathBuf>,
    pub os: GuestOs,
    pub vcpus: u32,
    pub memory_gib: u64,
    pub disk_gib: u64,
    pub creating: bool,
}

pub struct Workspace {
    focus: FocusHandle,
    store: Store,
    pub entries: Vec<Entry>,
    pub running: HashMap<Uuid, Running>,
    pub starting: HashSet<Uuid>,
    /// Machines whose folder is being removed.
    deleting: HashSet<Uuid>,
    /// Machines getting a new disk, so a second click does not race the first.
    pub adding_disk: HashSet<Uuid>,
    pub elsewhere: HashSet<Uuid>,
    pub hw: Option<Hardware>,
    scanning: bool,
    install: Arc<Install>,
    pub prefs: Prefs,
    pub layout: input::Layout,
    pub route: Route,
    history: Vec<Route>,
    pub settings_page: HashMap<Uuid, SettingsPage>,
    pub settings_search: Entity<TextInput>,
    pub library_search: Entity<TextInput>,
    pub form: NewMachineForm,
    palette: Option<palette::Palette>,
    pub rename: Entity<TextInput>,
    /// Machine folders whose configuration cannot be read.
    pub broken: Vec<(PathBuf, String)>,
    toasts: Vec<Toast>,
    next_toast: u64,
    pub dialog: Option<Dialog>,
    /// The file browser, while one is asked for.
    picker: Option<file_picker::FilePicker>,
    /// The folder the last chosen file was in.
    last_pick_dir: Option<PathBuf>,
    host_clipboard: String,
    reading_clipboard: bool,
    pub previews: HashMap<Uuid, Arc<RenderImage>>,
    /// Quitting: waiting for machines to shut down.
    quitting: bool,
    /// Quitting by turning machines off rather than shutting them down.
    quitting_force: bool,
    _subscriptions: Vec<Subscription>,
    _tick: Task<()>,
}

pub fn gib(mib: u64) -> String {
    if mib.is_multiple_of(1024) { format!("{} GiB", mib / 1024) } else { format!("{:.1} GiB", mib as f64 / 1024.0) }
}

pub fn bytes(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GiB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{} MiB", n >> 20),
        n => format!("{} KiB", n >> 10),
    }
}

pub fn os_name(os: GuestOs) -> &'static str {
    match os {
        GuestOs::Linux => "Linux",
        GuestOs::Windows => "Windows",
        GuestOs::Other => t("Other"),
    }
}

pub fn duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The guest's screen as the headset viewer reads it.
struct HeadsetFrames(Arc<vcube_vmm::Display>);

impl vcube_xr::FrameSource for HeadsetFrames {
    fn generation(&self) -> u64 {
        self.0.generation()
    }

    fn with_frame(&self, f: &mut dyn FnMut(u32, u32, &[u8])) {
        self.0.with_frame(|w, h, px| f(w, h, px));
    }
}

impl Workspace {
    pub fn new(prefs: Prefs, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| this.update(cx, |this, cx| this.should_close(window, cx)).unwrap_or(true));
        let store = Store::user().unwrap_or_else(|_| Store::at("virtualcube-machines"));
        let (entries, broken) = store.list_with_errors();
        let broken = broken.into_iter().map(|(p, e)| (p, e.to_string())).collect();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);

        let tick = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update_in(cx, |this, window, cx| this.tick(window, cx)).is_err() {
                    return;
                }
            }
        });
        let settings_search = cx.new(|cx| TextInput::new(cx, t("Search settings"), ""));
        let library_search = cx.new(|cx| TextInput::new(cx, t("Search machines"), ""));
        let subscriptions = vec![
            cx.subscribe(&settings_search, |_, _, _, cx| cx.notify()),
            cx.subscribe(&library_search, |_, _, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |this, window, cx| {
                if theme::apply(this.prefs.theme, window.appearance()) {
                    cx.notify();
                }
            }),
        ];
        theme::apply(prefs.theme, window.appearance());

        let route = Route::Library;
        let mut this = Self {
            focus,
            store,
            entries,
            running: HashMap::new(),
            starting: HashSet::new(),
            deleting: HashSet::new(),
            adding_disk: HashSet::new(),
            elsewhere: HashSet::new(),
            hw: None,
            scanning: false,
            install: Arc::new(Install::detect()),
            layout: prefs.keyboard_layout.resolve(),
            prefs,
            route,
            history: Vec::new(),
            settings_page: HashMap::new(),
            settings_search,
            library_search,
            form: NewMachineForm {
                name: cx.new(|cx| TextInput::new(cx, t("My machine"), "")),
                iso: None,
                os: GuestOs::Linux,
                vcpus: 4,
                memory_gib: 8,
                disk_gib: 64,
                creating: false,
            },
            palette: None,
            rename: cx.new(|cx| TextInput::new(cx, t("Name"), "")),
            broken,
            toasts: Vec::new(),
            next_toast: 0,
            dialog: None,
            picker: None,
            last_pick_dir: None,
            host_clipboard: String::new(),
            reading_clipboard: false,
            previews: HashMap::new(),
            quitting: false,
            quitting_force: false,
            _subscriptions: subscriptions,
            _tick: tick,
        };
        let rename = this.rename.clone();
        this._subscriptions.push(cx.subscribe_in(&rename, window, |this, _, ev: &TextInputEvent, window, cx| {
            if *ev == TextInputEvent::Submit
                && let Some(Dialog::Rename(id)) = this.dialog
            {
                this.finish_rename(id, window, cx);
            }
        }));
        // Enter in the name field of a new machine creates it.
        let name = this.form.name.clone();
        this._subscriptions.push(cx.subscribe_in(&name, window, |this, _, ev: &TextInputEvent, window, cx| {
            if *ev == TextInputEvent::Submit && this.route == Route::NewMachine {
                this.create_machine(window, cx);
            }
        }));
        this.refresh_elsewhere();
        this.rescan(false, cx);
        this
    }

    // Notifications.

    pub fn notify(&mut self, text: impl Into<SharedString>, severity: Severity) {
        self.next_toast += 1;
        self.toasts.push(Toast { id: self.next_toast, text: text.into(), severity, at: Instant::now() });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// Closes the dialog and gives the keyboard back to the view under it: the dialog's own
    /// field (renaming) would otherwise keep it while no longer shown.
    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.focus_route(window, cx);
        cx.notify();
    }

    fn name_of(&self, id: Uuid) -> String {
        self.entry(id).map(|e| e.config.name.clone()).unwrap_or_default()
    }

    // The store.

    fn reload(&mut self) {
        let (entries, broken) = self.store.list_with_errors();
        self.entries = entries;
        self.broken = broken.into_iter().map(|(p, e)| (p, e.to_string())).collect();
        self.refresh_elsewhere();
    }

    fn refresh_elsewhere(&mut self) {
        self.elsewhere = self
            .entries
            .iter()
            .filter(|e| !self.running.contains_key(&e.config.id) && !self.starting.contains(&e.config.id))
            .filter(|e| vcube_vmm::machine::running_elsewhere(&e.dir))
            .map(|e| e.config.id)
            .collect();
    }

    pub fn entry(&self, id: Uuid) -> Option<&Entry> {
        self.entries.iter().find(|e| e.config.id == id)
    }

    pub fn state(&self, id: Uuid) -> State {
        match self.running.get(&id) {
            Some(r) => match r.machine.state() {
                RunState::Running => State::Running,
                RunState::Paused => State::Paused,
                RunState::Stopping | RunState::Stopped => State::Stopping,
            },
            None if self.starting.contains(&id) => State::Starting,
            None if self.elsewhere.contains(&id) => State::Elsewhere,
            None => State::Off,
        }
    }

    /// The machine the user is looking at, if any.
    pub fn current_machine(&self) -> Option<Uuid> {
        match self.route {
            Route::Machine(id, _) => Some(id),
            _ => None,
        }
    }

    // Navigation.

    pub fn go(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if route == self.route {
            self.focus_route(window, cx);
            return;
        }
        // A machine's screen is shown only while it runs and shows it here.
        let route = match route {
            Route::Machine(id, Pane::Screen) if self.running.get(&id).and_then(|r| r.screen.as_ref()).is_none() => Route::Machine(id, Pane::Overview),
            r => r,
        };
        self.history.push(self.route);
        if self.history.len() > 50 {
            self.history.remove(0);
        }
        self.route = route;
        self.dialog = None;
        self.update_title(window);
        self.focus_route(window, cx);
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(r) = self.history.pop() {
            let valid = match r {
                Route::Machine(id, _) => self.entry(id).is_some(),
                _ => true,
            };
            if valid && r != self.route {
                self.route = r;
                self.update_title(window);
                self.focus_route(window, cx);
                cx.notify();
                return;
            }
        }
    }

    /// Selects a machine: its screen when it runs and shows one, else its overview.
    pub fn open_machine(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let pane = if self.running.get(&id).is_some_and(|r| r.screen.is_some()) { Pane::Screen } else { Pane::Overview };
        self.go(Route::Machine(id, pane), window, cx);
    }

    fn update_title(&self, window: &mut Window) {
        let title = match self.route {
            Route::Machine(id, _) => self.entry(id).map(|e| format!("{} — VirtualCUBE", e.config.name)),
            _ => None,
        };
        window.set_window_title(title.as_deref().unwrap_or("VirtualCUBE"));
    }

    /// Gives the keyboard to what the route shows: a guest's screen, a form's first field,
    /// or the window.
    fn focus_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.route {
            Route::Machine(id, Pane::Screen) => {
                if let Some(screen) = self.running.get(&id).and_then(|r| r.screen.clone()) {
                    let focus = screen.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                    return;
                }
            }
            Route::NewMachine => {
                let focus = self.form.name.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                return;
            }
            _ => {}
        }
        window.focus(&self.focus, cx);
    }

    /// The machines in the order the sidebar lists them.
    fn ordered_ids(&self) -> Vec<Uuid> {
        self.entries.iter().map(|e| e.config.id).collect()
    }

    fn step_machine(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.ordered_ids();
        if ids.is_empty() {
            return;
        }
        let at = self.current_machine().and_then(|id| ids.iter().position(|i| *i == id));
        let next = match (at, forward) {
            (Some(i), true) => (i + 1) % ids.len(),
            (Some(i), false) => (i + ids.len() - 1) % ids.len(),
            (None, true) => 0,
            (None, false) => ids.len() - 1,
        };
        self.open_machine(ids[next], window, cx);
    }

    // Machines.

    /// Changes a stopped machine's configuration and saves it.
    pub fn edit(&mut self, id: Uuid, cx: &mut Context<Self>, f: impl FnOnce(&mut VmConfig)) {
        // Controls are disabled while a machine runs; this catches what was asked before it
        // started and finished after (a file chooser, a disk being made).
        if self.state(id) != State::Off || self.deleting.contains(&id) {
            self.notify(t("Settings can be changed while the machine is off."), Severity::Warning);
            cx.notify();
            return;
        }
        let Some(entry) = self.entry(id) else { return };
        let mut config = entry.config.clone();
        f(&mut config);
        if config == entry.config {
            return;
        }
        match self.store.save(&config) {
            Ok(_) => self.reload(),
            Err(e) => self.notify(e.to_string(), Severity::Error),
        }
        cx.notify();
    }

    pub fn start(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entry(id).cloned() else { return };
        if self.deleting.contains(&id) {
            return;
        }
        if self.state(id) != State::Off {
            if self.state(id) == State::Elsewhere {
                self.notify(t("This machine is already running in another VirtualCUBE."), Severity::Warning);
                cx.notify();
            }
            return;
        }
        self.starting.insert(id);
        let install = self.install.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { Machine::start(entry, &install) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.starting.remove(&id);
                match result {
                    Ok((machine, events)) => this.adopt(id, machine, events, window, cx),
                    Err(vcube_vmm::machine::StartError::AlreadyRunning) => {
                        this.elsewhere.insert(id);
                        this.notify(t("This machine is already running in another VirtualCUBE."), Severity::Warning);
                    }
                    Err(e) => {
                        let name = this.name_of(id);
                        this.notify(tf("{name} could not start: {error}", &[("name", &name), ("error", &e)]), Severity::Error)
                    }
                }
                this.quit_if_done(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Takes a machine that has started into the window.
    fn adopt(&mut self, id: Uuid, machine: Arc<Machine>, events: crossbeam_channel::Receiver<MachineEvent>, window: &mut Window, cx: &mut Context<Self>) {
        let screen = machine.display.clone().map(|display| {
            let (m, scaling, layout) = (machine.clone(), self.prefs.scaling, self.layout);
            cx.new(|cx| ScreenView::new(m, display, scaling, layout, window, cx))
        });
        let headset = machine.entry.config.vr.show_in_headset.then(|| machine.display.clone()).flatten().map(|d| Self::headset_viewer(&machine, d));
        // Wake on the machine's signal: events, guest news, its end.
        let signal = machine.signal().clone();
        let watch = cx.spawn_in(window, async move |this, cx| {
            let mut seen = 0;
            loop {
                let next = signal.changed(seen).await;
                if this.update_in(cx, |this, window, cx| this.pump(id, window, cx)).is_err() {
                    return;
                }
                match next {
                    Some(s) => seen = s,
                    None => return,
                }
                // At most every 50 ms: guest news comes in bursts.
                cx.background_executor().timer(Duration::from_millis(50)).await;
            }
        });
        let text = self.host_clipboard.clone();
        if self.prefs.clipboard && !text.is_empty() {
            machine.set_clipboard(&text);
        }
        // A machine that finished starting after the user chose to quit goes the same way.
        if self.quitting {
            Self::stop_for_quit(machine.clone(), self.quitting_force, self.prefs.shutdown_timeout(), cx);
        }
        self.running.insert(id, Running { machine, events, screen, headset, usage: Usage::default(), _watch: watch });
        if self.current_machine() == Some(id) {
            self.open_machine(id, window, cx);
        }
    }

    /// Handles what a running machine sent.
    fn pump(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.running.get_mut(&id) else { return };
        let name = r.machine.entry.config.name.clone();
        let mut stopped = false;
        let mut notes = Vec::new();
        for ev in r.events.try_iter() {
            match ev {
                MachineEvent::Stopped { error } => {
                    if let Some(e) = error {
                        notes.push((tf("{name} stopped: {error}", &[("name", &name), ("error", &e)]), Severity::Error));
                    }
                    stopped = true;
                }
                MachineEvent::Clipboard(text) => {
                    if self.prefs.clipboard {
                        self.host_clipboard = text.clone();
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
                MachineEvent::Notice(text) => notes.push((format!("{name}: {text}"), Severity::Warning)),
                MachineEvent::Running | MachineEvent::Paused | MachineEvent::GuestChanged => {}
            }
        }
        if let Some(v) = &r.headset
            && let vcube_xr::ViewerState::Stopped { error } = v.state()
        {
            if let Some(e) = error {
                notes.push((tf("The headset view stopped: {error}", &[("error", &e)]), Severity::Error));
            }
            r.headset = None;
        }
        for (text, severity) in notes {
            self.notify(text, severity);
        }
        if stopped {
            if let Some(r) = self.running.remove(&id)
                && let Some(v) = r.headset
            {
                v.stop();
            }
            if let Some(old) = self.previews.remove(&id) {
                cx.drop_image(old, Some(window));
            }
            if self.dialog == Some(Dialog::TurnOff(id)) {
                self.dialog = None;
            }
            if self.route == Route::Machine(id, Pane::Screen) {
                self.route = Route::Machine(id, Pane::Overview);
                self.focus_route(window, cx);
            }
            self.quit_if_done(cx);
        }
        cx.notify();
    }

    fn headset_viewer(machine: &Arc<Machine>, display: Arc<vcube_vmm::Display>) -> vcube_xr::Viewer {
        let name = format!("VirtualCUBE: {}", machine.entry.config.name);
        vcube_xr::Viewer::start(Arc::new(HeadsetFrames(display)), &name, vcube_xr::ViewerOptions::default())
    }

    /// Shows a running machine's screen in the headset, or stops showing it.
    pub fn toggle_headset(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let Some(r) = self.running.get_mut(&id) else { return };
        match r.headset.take() {
            Some(v) => v.stop(),
            None => match r.machine.display.clone() {
                Some(d) => r.headset = Some(Self::headset_viewer(&r.machine, d)),
                None => self.notify(t("This machine shows its screen outside VirtualCUBE."), Severity::Info),
            },
        }
        cx.notify();
    }

    /// Runs a control action on a machine off the interface's thread.
    pub fn control(&mut self, id: Uuid, cx: &mut Context<Self>, f: impl FnOnce(&Machine) -> Result<(), String> + Send + 'static) {
        let Some(r) = self.running.get(&id) else { return };
        let machine = r.machine.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { f(&machine) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = result {
                    this.notify(e, Severity::Error);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn shut_down(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if !self.running.contains_key(&id) {
            return;
        }
        self.control(id, cx, |m| m.shutdown().map_err(|e| e.to_string()));
        let name = self.name_of(id);
        self.notify(tf("Asked {name} to shut down.", &[("name", &name)]), Severity::Info);
    }

    pub fn turn_off(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.control(id, cx, |m| {
            m.force_off();
            Ok(())
        });
    }

    pub fn toggle_pause(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let paused = self.state(id) == State::Paused;
        self.control(id, cx, move |m| if paused { m.resume() } else { m.pause() }.map_err(|e| e.to_string()));
    }

    /// Removes a stopped machine's folder, off the interface's thread: its disks can be large.
    pub fn delete(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        if self.state(id) != State::Off {
            self.notify(t("Only a machine that is off can be deleted."), Severity::Warning);
            return;
        }
        if !self.deleting.insert(id) {
            return;
        }
        let name = self.name_of(id);
        let store = Store::at(self.store.root());
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { store.delete(id) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.deleting.remove(&id);
                match result {
                    Ok(()) => {
                        this.reload();
                        this.history.retain(|r| !matches!(r, Route::Machine(m, _) if *m == id));
                        this.settings_page.remove(&id);
                        if this.current_machine() == Some(id) {
                            this.route = Route::Library;
                            this.update_title(window);
                            this.focus_route(window, cx);
                        }
                        this.notify(tf("Deleted {name}.", &[("name", &name)]), Severity::Success);
                    }
                    Err(e) => {
                        // Part of the folder may be gone: show what is left.
                        this.reload();
                        this.notify(tf("{name} could not be deleted: {error}", &[("name", &name), ("error", &e)]), Severity::Error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Whether a machine's folder is being removed.
    pub fn is_deleting(&self, id: Uuid) -> bool {
        self.deleting.contains(&id)
    }

    pub fn rescan(&mut self, announce: bool, cx: &mut Context<Self>) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        cx.spawn(async move |this, cx| {
            let hw = cx.background_executor().spawn(async move { Hardware::scan() }).await;
            let _ = this.update(cx, |this, cx| {
                // The new machine form starts at sizes that may be more than this host has.
                this.form.vcpus = this.form.vcpus.clamp(1, hw.caps.cpus.max(1));
                this.form.memory_gib = this.form.memory_gib.clamp(1, (hw.caps.memory_mib / 1024).max(1));
                this.hw = Some(hw);
                this.scanning = false;
                if announce {
                    this.notify(t("Rescanned the host's hardware."), Severity::Info);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_prefs(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Prefs)) {
        let before = self.prefs.clone();
        f(&mut self.prefs);
        if self.prefs == before {
            return;
        }
        self.prefs.save();
        crate::i18n::set(self.prefs.language);
        theme::apply(self.prefs.theme, window.appearance());
        self.layout = self.prefs.keyboard_layout.resolve();
        for r in self.running.values() {
            if let Some(s) = &r.screen {
                let (scaling, layout) = (self.prefs.scaling, self.layout);
                s.update(cx, |s, cx| s.configure(scaling, layout, cx));
            }
        }
        self.update_title(window);
        window.refresh();
        cx.notify();
    }

    // Periodic work.

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The desktop's appearance may change without GPUI being told.
        let mut changed = theme::apply(self.prefs.theme, window.appearance());
        for r in self.running.values_mut() {
            r.usage = r.machine.usage();
        }
        changed |= !self.running.is_empty();

        // Previews of running machines, for the library and the overview.
        let wants_previews = self.prefs.previews && matches!(self.route, Route::Library | Route::Machine(_, Pane::Overview)) && window.is_window_active();
        if wants_previews {
            for (id, r) in &self.running {
                let Some(display) = &r.machine.display else { continue };
                let Some((w, h, px)) = display.thumbnail(640, 360) else { continue };
                // RenderImage holds BGRA, which the thumbnail is; image's buffer type only
                // carries it.
                let Some(buffer) = image::RgbaImage::from_raw(w, h, px) else { continue };
                let new = Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(buffer), 1)));
                if let Some(old) = self.previews.insert(*id, new) {
                    cx.drop_image(old, Some(window));
                }
            }
            changed = true;
        }

        let before = self.toasts.len();
        self.toasts.retain(|x| {
            x.at.elapsed()
                < match x.severity {
                    Severity::Error => Duration::from_secs(20),
                    Severity::Warning => Duration::from_secs(12),
                    _ => Duration::from_secs(6),
                }
        });
        changed |= before != self.toasts.len();

        if self.running.is_empty() && self.starting.is_empty() && self.route == Route::Library {
            let before = self.elsewhere.len();
            self.refresh_elsewhere();
            changed |= before != self.elsewhere.len();
        }

        self.sync_clipboard(window, cx);
        if changed {
            cx.notify();
        }
    }

    /// Gives running guests the host's clipboard when it changed.
    fn sync_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.prefs.clipboard || self.reading_clipboard || self.running.is_empty() || !window.is_window_active() {
            return;
        }
        let wanted = self.running.values().any(|r| r.machine.guest.lock().features & cube_protocol::features::CLIPBOARD != 0);
        if !wanted {
            return;
        }
        self.reading_clipboard = true;
        let read = cx.read_from_clipboard_async();
        cx.spawn(async move |this, cx| {
            let text = read.await.ok().flatten().and_then(|item| item.text());
            let _ = this.update(cx, |this, _| {
                this.reading_clipboard = false;
                if let Some(text) = text
                    && text != this.host_clipboard
                {
                    this.host_clipboard = text.clone();
                    for r in this.running.values() {
                        r.machine.set_clipboard(&text);
                    }
                }
            });
        })
        .detach();
    }

    // Quitting.

    /// Closing the window with machines running asks what to do with them; asked again
    /// while they shut down, it offers to turn them off at once.
    fn should_close(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.running.is_empty() && self.starting.is_empty() {
            return true;
        }
        self.dialog = Some(Dialog::Quit);
        cx.notify();
        false
    }

    pub fn request_quit(&mut self, cx: &mut Context<Self>) {
        if self.running.is_empty() && self.starting.is_empty() {
            cx.quit();
        } else {
            self.dialog = Some(Dialog::Quit);
            cx.notify();
        }
    }

    /// Quits once quitting was asked for and no machine runs or is starting.
    fn quit_if_done(&mut self, cx: &mut Context<Self>) {
        if self.quitting && self.running.is_empty() && self.starting.is_empty() {
            cx.quit();
        }
    }

    /// Shuts every machine down (turning off those that do not within the timeout), then
    /// quits.
    pub fn quit_after_shutdown(&mut self, force: bool, cx: &mut Context<Self>) {
        self.dialog = None;
        self.quitting = true;
        self.quitting_force |= force;
        // Once asked to turn machines off, a later shut down does not undo it.
        let force = self.quitting_force;
        if self.running.is_empty() {
            // Machines still starting are shut down when they have started.
            self.quit_if_done(cx);
            cx.notify();
            return;
        }
        let timeout = self.prefs.shutdown_timeout();
        for r in self.running.values() {
            Self::stop_for_quit(r.machine.clone(), force, timeout, cx);
        }
        let n = self.running.len() + self.starting.len();
        self.notify(
            match (force, n) {
                (true, 1) => t("Turning off the machine…").to_owned(),
                (true, _) => tf("Turning off {n} machines…", &[("n", &n)]),
                (false, 1) => t("Waiting for the machine to shut down…").to_owned(),
                (false, _) => tf("Waiting for {n} machines to shut down…", &[("n", &n)]),
            },
            Severity::Info,
        );
        cx.notify();
    }

    /// Turns a machine off, or shuts it down and turns it off after `timeout`, off the
    /// interface's thread.
    fn stop_for_quit(machine: Arc<Machine>, force: bool, timeout: Duration, cx: &mut Context<Self>) {
        cx.background_executor()
            .spawn(async move {
                if force {
                    machine.force_off();
                } else {
                    machine.shutdown_and_wait(timeout);
                }
            })
            .detach();
    }

    // Actions.

    fn register_actions(&self, root: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let machine_action = |this: &mut Self| this.current_machine();
        root.on_action(cx.listener(|this, _: &CommandPalette, window, cx| this.toggle_palette(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| this.set_prefs(window, cx, |p| p.sidebar = !p.sidebar)))
            .on_action(cx.listener(|this, _: &GoLibrary, window, cx| this.go(Route::Library, window, cx)))
            .on_action(cx.listener(|this, _: &GoHost, window, cx| this.go(Route::Host, window, cx)))
            .on_action(cx.listener(|this, _: &GoPreferences, window, cx| this.go(Route::Preferences, window, cx)))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.back(window, cx)))
            .on_action(cx.listener(|this, _: &NewMachine, window, cx| this.go(Route::NewMachine, window, cx)))
            .on_action(cx.listener(move |this, _: &ShowScreen, window, cx| {
                if let Some(id) = machine_action(this) {
                    this.go(Route::Machine(id, Pane::Screen), window, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowOverview, window, cx| {
                if let Some(id) = machine_action(this) {
                    this.go(Route::Machine(id, Pane::Overview), window, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ShowSettings, window, cx| {
                if let Some(id) = machine_action(this) {
                    this.go(Route::Machine(id, Pane::Settings), window, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &StartMachine, window, cx| {
                if let Some(id) = machine_action(this) {
                    if this.state(id).is_on() {
                        this.go(Route::Machine(id, Pane::Screen), window, cx);
                    } else {
                        this.start(id, window, cx);
                    }
                }
            }))
            .on_action(cx.listener(move |this, _: &ShutDownMachine, _, cx| {
                if let Some(id) = machine_action(this) {
                    this.shut_down(id, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &RestartMachine, _, cx| {
                if let Some(id) = machine_action(this) {
                    this.control(id, cx, |m| m.reboot().map_err(|e| e.to_string()));
                }
            }))
            .on_action(cx.listener(move |this, _: &TurnOffMachine, _, cx| {
                if let Some(id) = machine_action(this)
                    && this.state(id).is_on()
                {
                    this.dialog = Some(Dialog::TurnOff(id));
                    cx.notify();
                }
            }))
            .on_action(cx.listener(move |this, _: &PauseMachine, _, cx| {
                if let Some(id) = machine_action(this) {
                    this.toggle_pause(id, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &ResetMachine, _, cx| {
                if let Some(id) = machine_action(this) {
                    this.control(id, cx, |m| m.reset().map_err(|e| e.to_string()));
                }
            }))
            .on_action(cx.listener(move |this, _: &SendCtrlAltDel, _, _| {
                if let Some(r) = machine_action(this).and_then(|id| this.running.get(&id)) {
                    r.machine.key_combo(&[input::code::LEFTCTRL, input::code::LEFTALT, input::code::DELETE]);
                }
            }))
            .on_action(cx.listener(move |this, _: &ToggleHeadsetView, _, cx| {
                if let Some(id) = machine_action(this) {
                    this.toggle_headset(id, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleScaling, window, cx| {
                this.set_prefs(window, cx, |p| p.scaling = if p.scaling == Scaling::Fit { Scaling::Native } else { Scaling::Fit })
            }))
            .on_action(cx.listener(|this, _: &Rescan, _, cx| this.rescan(true, cx)))
            .on_action(cx.listener(|this, _: &ReleaseKeyboard, window, cx| {
                window.focus(&this.focus, cx);
                this.notify(t("The keyboard is back with VirtualCUBE. Click the screen to give it to the guest again."), Severity::Info);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NextMachine, window, cx| this.step_machine(true, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousMachine, window, cx| this.step_machine(false, window, cx)))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(|this, _: &Quit, _, cx| this.request_quit(cx)))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                if this.picker.take().is_none() && this.palette.take().is_none() {
                    this.dialog = None;
                }
                this.focus_route(window, cx);
                cx.notify();
            }))
    }

    fn render_route(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.route {
            Route::Library => self.render_library(window, cx),
            Route::Machine(id, pane) => {
                if self.entry(id).is_none() {
                    return self.render_library(window, cx);
                }
                self.render_machine(id, pane, window, cx)
            }
            Route::NewMachine => self.render_new_machine(window, cx),
            Route::Host => self.render_host(window, cx),
            Route::Preferences => self.render_preferences(window, cx),
        }
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = p();
        let full_screen = matches!(self.route, Route::Machine(_, Pane::Screen)) && window.is_fullscreen();
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .when(self.prefs.sidebar && !full_screen, |d| d.child(self.render_sidebar(window, cx)))
            .child(div().flex().flex_col().flex_1().min_w_0().min_h_0().bg(th.background).child(self.render_route(window, cx)));
        let root = div()
            .id("workspace")
            .key_context(if self.dialog.is_some() || self.palette.is_some() || self.picker.is_some() { "Workspace Modal" } else { "Workspace" })
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(th.background)
            .text_color(th.text)
            .text_size(theme::text_size())
            .font_family(theme::font())
            .when(!full_screen, |d| d.child(self.render_title_bar(window, cx)))
            .child(body)
            .child(self.render_toasts(cx))
            .when_some(self.render_dialog(window, cx), |d, e| d.child(e))
            .when_some(self.render_picker(cx), |d, e| d.child(e))
            .when_some(self.render_palette_overlay(cx), |d, p| d.child(p))
            .children(chrome::resize_handles(window));
        self.register_actions(root, cx)
    }
}
