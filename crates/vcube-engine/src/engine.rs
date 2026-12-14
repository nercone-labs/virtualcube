//! A user's machines, as the API sees them: the library, the running machines, the host,
//! and events for everyone watching.
//!
//! Every method takes `&self` and may be called from any thread at once; what changes is
//! announced to subscribers ([`Engine::subscribe`]). Operations on one machine are
//! serialized by a lock of its own, so two clients cannot start it twice or delete it while
//! it starts.

use crate::config::*;
use crate::deps::{self, Distro, Installer, Need};
use crate::host::{self, HostCapabilities};
use crate::images;
use crate::runtime::machine::{self, Install, Machine, MachineEvent, RunState, StartContext, StartError};
use crate::runtime::{Display, qmp::QmpError};
use crate::settings::Settings;
use crate::store::{Entry, Store};
use crossbeam_channel::{Receiver, Sender};
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;
use vcube_api::client::EngineInfo;
use vcube_api::protocol::*;

type Result<T> = std::result::Result<T, ApiError>;

fn err(code: ErrorCode, message: impl Into<String>) -> ApiError {
    ApiError::new(code, message)
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl From<crate::Error> for ApiError {
    fn from(e: crate::Error) -> Self {
        match e {
            crate::Error::Invalid(m) | crate::Error::Parse(m) => err(ErrorCode::Invalid, m),
            crate::Error::Missing(m) => err(ErrorCode::Host, format!("missing {m}")),
            e @ crate::Error::Io { .. } => err(ErrorCode::Io, e.to_string()),
        }
    }
}

impl From<images::ImageError> for ApiError {
    fn from(e: images::ImageError) -> Self {
        match e {
            images::ImageError::NoQemuImg => err(ErrorCode::Host, e.to_string()),
            images::ImageError::Io(e) => err(ErrorCode::Io, e.to_string()),
            images::ImageError::Failed(m) => err(ErrorCode::Io, m),
        }
    }
}

impl From<QmpError> for ApiError {
    fn from(e: QmpError) -> Self {
        err(ErrorCode::Internal, format!("QEMU: {e}"))
    }
}

impl From<StartError> for ApiError {
    fn from(e: StartError) -> Self {
        match e {
            StartError::Config(c) => c.into(),
            StartError::AlreadyRunning => err(ErrorCode::State, e.to_string()),
            StartError::Host(m) => err(ErrorCode::Host, m),
            e @ StartError::Io { .. } => err(ErrorCode::Io, e.to_string()),
            StartError::Qmp(q) => q.into(),
        }
    }
}

/// What the host has, and how to get what it lacks.
pub struct HostState {
    pub caps: HostCapabilities,
    pub distro: Distro,
    pub installer: Option<Installer>,
}

/// What the engine knows of a machine besides its configuration.
#[derive(Default)]
struct Runtime {
    /// While no QEMU runs: stopped, or starting.
    state: MachineState,
    machine: Option<Arc<Machine>>,
    notices: Vec<String>,
    last_error: Option<String>,
    started_at: Option<u64>,
    usage: Usage,
    headset: Option<vcube_xr::Viewer>,
}

pub struct Engine {
    store: Store,
    settings: Settings,
    install: Install,
    host: RwLock<Arc<HostState>>,
    runtime: Mutex<HashMap<Uuid, Runtime>>,
    /// One lock per machine, held through starts, stops and disk work.
    locks: Mutex<HashMap<Uuid, Arc<Mutex<()>>>>,
    subscribers: Mutex<Vec<Sender<Event>>>,
    started_at: u64,
    stopping: AtomicBool,
}

/// Shows a display in the headset viewer.
struct HeadsetFrames(Arc<Display>);

impl vcube_xr::FrameSource for HeadsetFrames {
    fn generation(&self) -> u64 {
        self.0.generation()
    }

    fn with_frame(&self, f: &mut dyn FnMut(u32, u32, &[u8])) {
        self.0.with_frame(|w, h, px| {
            if w > 0 && h > 0 {
                f(w, h, px)
            }
        })
    }
}

fn guest_info(m: &Machine) -> GuestInfo {
    use cube_protocol::features as f;
    use cube_protocol::message::gpu_api as g;
    let s = m.guest.lock();
    let mut features = Vec::new();
    for (bit, name) in [
        (f::CLIPBOARD, "clipboard"),
        (f::DISPLAY_CAPTURE, "capture"),
        (f::INPUT_INJECT, "input"),
        (f::CAMERA, "camera"),
        (f::TIME_SYNC, "time"),
        (f::NET_TUNING, "network"),
        (f::GPU_INFO, "gpu"),
        (f::DISPLAY_RESIZE, "resize"),
        (f::POWER, "power"),
    ] {
        if s.connected && s.features & bit != 0 {
            features.push(name.to_owned());
        }
    }
    let mut apis = Vec::new();
    for (bit, name) in [
        (g::VULKAN, "Vulkan"),
        (g::OPENGL, "OpenGL"),
        (g::OPENCL, "OpenCL"),
        (g::HIP, "HIP"),
        (g::CUDA, "CUDA"),
        (g::DIRECT3D11, "Direct3D 11"),
        (g::DIRECT3D12, "Direct3D 12"),
        (g::VAAPI, "VA-API"),
    ] {
        if s.gpu_apis & bit != 0 {
            apis.push(name.to_owned());
        }
    }
    GuestInfo {
        connected: s.connected,
        agent: s.software.clone(),
        os_name: s.os_name.clone(),
        kernel: s.kernel.clone(),
        hostname: s.hostname.clone(),
        addresses: sorted_addresses(&s.addresses),
        gpu_renderer: s.gpu_renderer.clone(),
        gpu_driver: s.gpu_driver.clone(),
        gpu_apis: apis,
        logged_in: s.logged_in,
        locked: s.locked,
        features,
    }
}

/// The guest's addresses, the ones a person would use first: IPv4, then global IPv6, then
/// link-local ones.
fn sorted_addresses(text: &str) -> Vec<String> {
    let mut list: Vec<String> = text.split([',', ' ', ';']).filter(|a| !a.is_empty()).map(str::to_owned).collect();
    let rank = |a: &str| match a.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v)) if v.is_link_local() => 2,
        Ok(std::net::IpAddr::V4(_)) => 0,
        Ok(std::net::IpAddr::V6(v)) if v.segments()[0] & 0xffc0 == 0xfe80 => 3,
        Ok(std::net::IpAddr::V6(_)) => 1,
        Err(_) => 4,
    };
    list.sort_by_key(|a| rank(a));
    list
}

/// A share of the host for a new machine: half its CPUs (2 to 8) and a quarter of its
/// memory (2 to 16 GiB, 4 for Windows), in whole GiB.
fn default_size(caps: &HostCapabilities, os: GuestOs) -> (u32, u64) {
    let vcpus = (caps.cpus / 2).clamp(2, 8).min(caps.cpus.max(1));
    let min = if os == GuestOs::Windows { 4096 } else { 2048 };
    let quarter = (caps.memory_mib / 4) / 1024 * 1024;
    let memory = quarter.clamp(min, 16384).min(caps.memory_mib.saturating_sub(1024).max(1024));
    (vcpus, memory)
}

/// Whether two configurations differ in more than what applies without a restart.
fn needs_restart(old: &VmConfig, new: &VmConfig) -> bool {
    let strip = |c: &VmConfig| {
        let mut c = c.clone();
        c.name = String::new();
        c.description = String::new();
        c.autostart = false;
        c.cube.clipboard = true;
        c.cube.auto_resize = true;
        c.vr.show_in_headset = false;
        c
    };
    strip(old) != strip(new)
}

impl Engine {
    /// The engine for `settings`. Probes the host (each QEMU is run only the first time).
    pub fn new(settings: Settings) -> std::result::Result<Arc<Self>, String> {
        let root = settings.machines_dir().ok_or("no home directory to keep machines in")?;
        std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        let engine = Arc::new(Self {
            store: Store::at(root),
            install: Install::detect(),
            host: RwLock::new(Arc::new(Self::detect_host(&settings))),
            settings,
            runtime: Mutex::new(HashMap::new()),
            locks: Mutex::new(HashMap::new()),
            subscribers: Mutex::new(Vec::new()),
            started_at: now_secs(),
            stopping: AtomicBool::new(false),
        });
        let weak = Arc::downgrade(&engine);
        let _ = std::thread::Builder::new().name("stats".into()).spawn(move || {
            while let Some(e) = weak.upgrade() {
                if e.stopping.load(Ordering::SeqCst) {
                    break;
                }
                e.sample();
                drop(e);
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        Ok(engine)
    }

    fn detect_host(settings: &Settings) -> HostState {
        let caps = HostCapabilities::detect(settings.qemu.as_deref());
        let distro = Distro::detect();
        let installer = Installer::detect(distro.family);
        HostState { caps, distro, installer }
    }

    /// What the host has, probed again.
    pub fn refresh_host(&self) -> Arc<HostState> {
        let fresh = Arc::new(Self::detect_host(&self.settings));
        *self.host.write() = fresh.clone();
        fresh
    }

    pub fn host(&self) -> Arc<HostState> {
        self.host.read().clone()
    }

    pub fn info(&self, socket: &Path) -> EngineInfo {
        EngineInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            protocol: PROTOCOL_VERSION,
            pid: std::process::id(),
            socket: socket.to_owned(),
            machines_dir: self.store.root().to_owned(),
            running: self.running_count() as u32,
            started_at: self.started_at,
        }
    }

    /// Machines whose QEMU runs, or that are starting.
    pub fn running_count(&self) -> usize {
        self.runtime.lock().values().filter(|r| r.machine.is_some() || r.state == MachineState::Starting).count()
    }

    // --- Events ---

    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = crossbeam_channel::unbounded();
        self.subscribers.lock().push(tx);
        rx
    }

    fn emit(&self, event: Event) {
        self.subscribers.lock().retain(|s| s.send(event.clone()).is_ok());
    }

    fn emit_changed(&self, id: Uuid) {
        if let Ok(entry) = self.store.load(id) {
            let summary = self.summary(&entry);
            self.emit(Event::MachineChanged { machine: summary });
        }
    }

    fn notice(&self, id: Option<Uuid>, level: NoticeLevel, text: impl Into<String>) {
        self.emit(Event::Notice { id, level, text: text.into() });
    }

    /// Usage figures of running machines, every two seconds.
    fn sample(&self) {
        let machines: Vec<(Uuid, Arc<Machine>)> = self.runtime.lock().iter().filter_map(|(id, r)| Some((*id, r.machine.clone()?))).collect();
        for (id, m) in machines {
            if m.is_stopped() {
                continue;
            }
            let usage = m.usage();
            if let Some(r) = self.runtime.lock().get_mut(&id) {
                r.usage = usage;
            }
            self.emit(Event::Stats { id, usage });
        }
        // Headsets whose session ended.
        let mut ended = Vec::new();
        for (id, r) in self.runtime.lock().iter_mut() {
            if let Some(v) = &r.headset
                && let vcube_xr::ViewerState::Stopped { error } = v.state()
            {
                ended.push((*id, error));
                r.headset = None;
            }
        }
        for (id, error) in ended {
            if let Some(e) = error {
                self.notice(Some(id), NoticeLevel::Warning, format!("The headset view ended: {e}"));
            }
            self.emit_changed(id);
        }
    }

    // --- The library ---

    fn lock_of(&self, id: Uuid) -> Arc<Mutex<()>> {
        self.locks.lock().entry(id).or_default().clone()
    }

    /// Finds a machine by its ID, an unambiguous start of it, or its name (in any case).
    pub fn resolve(&self, key: &str) -> Result<Entry> {
        let key = key.trim();
        if let Ok(id) = Uuid::parse_str(key) {
            return self.store.load(id).map_err(|e| match e {
                crate::Error::Io { .. } => err(ErrorCode::NotFound, format!("no machine has the ID {id}")),
                other => other.into(),
            });
        }
        let all = self.store.list();
        let lower = key.to_lowercase();
        if let Some(e) = all.iter().find(|e| e.config.name == key) {
            return Ok(e.clone());
        }
        let by_name: Vec<&Entry> = all.iter().filter(|e| e.config.name.to_lowercase() == lower).collect();
        if by_name.len() == 1 {
            return Ok(by_name[0].clone());
        }
        if key.len() >= 4 {
            let by_id: Vec<&Entry> = all.iter().filter(|e| e.config.id.to_string().starts_with(&lower)).collect();
            if by_id.len() == 1 {
                return Ok(by_id[0].clone());
            }
        }
        // The start of a name, when only one name starts so.
        if !lower.is_empty() {
            let by_prefix: Vec<&Entry> = all.iter().filter(|e| e.config.name.to_lowercase().starts_with(&lower)).collect();
            match by_prefix.len() {
                1 => return Ok(by_prefix[0].clone()),
                0 => {}
                _ => {
                    let names: Vec<&str> = by_prefix.iter().map(|e| e.config.name.as_str()).collect();
                    return Err(err(ErrorCode::NotFound, format!("{key:?} could be any of: {}", names.join(", "))));
                }
            }
        }
        Err(err(ErrorCode::NotFound, format!("no machine is called {key:?}")))
    }

    fn summary(&self, entry: &Entry) -> MachineSummary {
        let c = &entry.config;
        let rt = self.runtime.lock();
        let r = rt.get(&c.id);
        let machine = r.and_then(|r| r.machine.as_ref());
        let state = match machine {
            Some(m) => match m.state() {
                RunState::Running => MachineState::Running,
                RunState::Paused => MachineState::Paused,
                RunState::Stopping => MachineState::Stopping,
                RunState::Stopped => MachineState::Stopped,
            },
            None => r.map(|r| r.state).unwrap_or_default(),
        };
        MachineSummary {
            id: c.id,
            name: c.name.clone(),
            os: c.os,
            description: c.description.clone(),
            state,
            vcpus: c.cpu.vcpus,
            memory_mib: c.memory.size_mib,
            autostart: c.autostart,
            has_display: machine.is_some_and(|m| m.display.is_some()),
            started_at: r.and_then(|r| r.started_at).filter(|_| machine.is_some()),
            usage: r.filter(|_| machine.is_some()).map(|r| r.usage).unwrap_or_default(),
            guest: machine.map(|m| guest_info(m)).unwrap_or_default(),
            notices: r.map(|r| r.notices.clone()).unwrap_or_default(),
            last_error: r.and_then(|r| r.last_error.clone()),
            config_error: None,
        }
    }

    pub fn list(&self) -> Vec<MachineSummary> {
        let (entries, errors) = self.store.list_with_errors();
        let mut out: Vec<MachineSummary> = entries.iter().map(|e| self.summary(e)).collect();
        // A machine whose file cannot be read is listed, so the user sees why it is missing.
        for (dir, e) in errors {
            let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(MachineSummary { id: Uuid::parse_str(&name).unwrap_or_default(), name, config_error: Some(e.to_string()), ..MachineSummary::default() });
        }
        out
    }

    fn disks(entry: &Entry) -> Vec<DiskInfo> {
        entry
            .config
            .disks
            .iter()
            .enumerate()
            .map(|(index, d)| {
                let path = if d.path.is_absolute() { d.path.clone() } else { entry.dir.join(&d.path) };
                let info = images::info(&path).ok();
                DiskInfo {
                    index,
                    exists: path.exists(),
                    format: info.as_ref().map(|i| i.format.clone()).unwrap_or_else(|| d.format.as_str().into()),
                    virtual_size: info.as_ref().map(|i| i.virtual_size).unwrap_or(0),
                    actual_size: info.as_ref().map(|i| i.actual_size).unwrap_or(0),
                    path,
                }
            })
            .collect()
    }

    pub fn get(&self, key: &str) -> Result<MachineDetails> {
        let entry = self.resolve(key)?;
        Ok(self.details(&entry))
    }

    fn details(&self, entry: &Entry) -> MachineDetails {
        let machine = self.machine_of(entry.config.id);
        let headset = self.runtime.lock().get(&entry.config.id).is_some_and(|r| r.headset.is_some());
        let runtime = machine.map(|m| RuntimeInfo {
            qemu: m.qemu_build.path.clone(),
            qemu_version: m.qemu_build.version_text.clone(),
            pid: m.pid(),
            accelerator: m.accel.name().into(),
            run_dir: m.run.dir.clone(),
            usb: m.usb_ids(),
            headset,
        });
        MachineDetails { summary: self.summary(entry), config: entry.config.clone(), dir: entry.dir.clone(), disks: Self::disks(entry), runtime }
    }

    fn machine_of(&self, id: Uuid) -> Option<Arc<Machine>> {
        self.runtime.lock().get(&id).and_then(|r| r.machine.clone()).filter(|m| !m.is_stopped())
    }

    /// The running machine `key` names.
    pub fn running(&self, key: &str) -> Result<(Entry, Arc<Machine>)> {
        let entry = self.resolve(key)?;
        let m = self.machine_of(entry.config.id).ok_or_else(|| err(ErrorCode::State, format!("{} is not running", entry.config.name)))?;
        Ok((entry, m))
    }

    fn ensure_stopped(&self, entry: &Entry, what: &str) -> Result<()> {
        let rt = self.runtime.lock();
        let r = rt.get(&entry.config.id);
        if r.is_some_and(|r| r.machine.as_ref().is_some_and(|m| !m.is_stopped()) || r.state == MachineState::Starting) || machine::running_elsewhere(&entry.dir)
        {
            return Err(err(ErrorCode::State, format!("{} is running: shut it down to {what}", entry.config.name)));
        }
        Ok(())
    }

    fn unique_name(&self, name: &str, except: Option<Uuid>) -> Result<()> {
        let lower = name.trim().to_lowercase();
        if self.store.list().iter().any(|e| Some(e.config.id) != except && e.config.name.trim().to_lowercase() == lower) {
            return Err(err(ErrorCode::Invalid, format!("a machine is already called {name:?}")));
        }
        Ok(())
    }

    /// A name like `name` that no machine has: `name`, `name 2`, `name 3`...
    fn free_name(&self, name: &str) -> String {
        let taken: Vec<String> = self.store.list().iter().map(|e| e.config.name.trim().to_lowercase()).collect();
        if !taken.contains(&name.trim().to_lowercase()) {
            return name.to_owned();
        }
        (2..).map(|n| format!("{name} {n}")).find(|c| !taken.contains(&c.to_lowercase())).expect("a free name")
    }

    pub fn create(self: &Arc<Self>, p: CreateParams) -> Result<MachineDetails> {
        let host = self.host();
        let name = p.name.trim();
        if name.is_empty() {
            return Err(err(ErrorCode::Invalid, "the machine needs a name"));
        }
        self.unique_name(name, None)?;
        let mut c = match p.config {
            Some(mut c) => {
                c.id = Uuid::new_v4();
                c.name = name.to_owned();
                for (i, nic) in c.network.iter_mut().enumerate() {
                    nic.mac = mac_from_uuid(c.id, i as u8);
                }
                c
            }
            None => {
                let mut c = VmConfig::new(name, p.os);
                let (vcpus, memory) = default_size(&host.caps, p.os);
                c.cpu.vcpus = vcpus;
                c.memory.size_mib = memory;
                c
            }
        };
        if p.vcpus > 0 {
            c.cpu.vcpus = p.vcpus;
            c.cpu.threads = 1;
            c.cpu.pin.clear();
        }
        if p.memory_mib > 0 {
            c.memory.size_mib = p.memory_mib;
        }
        let bus = p.disk_bus.unwrap_or(match c.os {
            GuestOs::Linux => DiskBus::Virtio,
            GuestOs::Windows => DiskBus::Nvme,
            GuestOs::Other => DiskBus::Sata,
        });
        if let Some(secure_boot) = p.secure_boot
            && c.firmware.kind == FirmwareKind::Uefi
        {
            c.firmware.secure_boot = secure_boot;
        }
        if let Some(iso) = &p.iso {
            let iso = std::path::absolute(iso).map_err(|e| err(ErrorCode::Io, e.to_string()))?;
            if !iso.is_file() {
                return Err(err(ErrorCode::NotFound, format!("{} does not exist", iso.display())));
            }
            c.cdroms.push(iso);
        }
        c.validate().map_err(|e| err(ErrorCode::Invalid, e.to_string()))?;
        let dir = self.store.save(&c)?;
        let made = (|| -> Result<()> {
            if let Some(existing) = &p.existing_disk {
                let existing = std::path::absolute(existing).map_err(|e| err(ErrorCode::Io, e.to_string()))?;
                let info = images::info(&existing)?;
                let format = if info.format == "raw" { DiskFormat::Raw } else { DiskFormat::Qcow2 };
                if !matches!(info.format.as_str(), "raw" | "qcow2") {
                    return Err(err(
                        ErrorCode::Invalid,
                        format!("{} is a {} image: convert it to qcow2 first (qemu-img convert -O qcow2)", existing.display(), info.format),
                    ));
                }
                let path = if p.copy_disk {
                    let name = PathBuf::from(format!("disk0.{}", format.as_str()));
                    images::copy(&existing, format, &dir.join(&name), false)?;
                    name
                } else {
                    existing
                };
                c.disks.push(Disk { path, format, bus, cache: DiskCache::None, discard: true, readonly: false, queues: 0 });
            } else if p.disk_gib > 0 {
                let name = PathBuf::from("disk0.qcow2");
                images::create(&dir.join(&name), p.disk_gib, DiskFormat::Qcow2)?;
                c.disks.push(Disk { path: name, format: DiskFormat::Qcow2, bus, cache: DiskCache::None, discard: true, readonly: false, queues: 0 });
            }
            self.store.save(&c)?;
            Ok(())
        })();
        if let Err(e) = made {
            let _ = self.store.delete(c.id);
            return Err(e);
        }
        let entry = self.store.load(c.id)?;
        log::info!("created {} ({})", c.name, c.id);
        self.emit(Event::MachineAdded { machine: self.summary(&entry) });
        if p.start {
            self.start(&c.id.to_string())?;
        }
        Ok(self.details(&self.store.load(c.id)?))
    }

    pub fn update(&self, key: &str, mut config: VmConfig) -> Result<UpdateResult> {
        let entry = self.resolve(key)?;
        let lock = self.lock_of(entry.config.id);
        let _g = lock.lock();
        config.id = entry.config.id;
        config.name = config.name.trim().to_owned();
        config.validate().map_err(|e| err(ErrorCode::Invalid, e.to_string()))?;
        if config.name != entry.config.name {
            self.unique_name(&config.name, Some(config.id))?;
        }
        self.store.save(&config)?;
        let running = self.machine_of(config.id).is_some();
        let restart_required = running && needs_restart(&entry.config, &config);
        // What applies at once.
        if let Some(m) = self.machine_of(config.id)
            && config.cube.clipboard != entry.config.cube.clipboard
        {
            log::debug!("{}: clipboard sharing changed while running; it applies at the next start", m.entry.config.name);
        }
        let entry = self.store.load(config.id)?;
        self.emit(Event::MachineChanged { machine: self.summary(&entry) });
        Ok(UpdateResult { machine: self.details(&entry), restart_required })
    }

    pub fn delete(&self, key: &str) -> Result<()> {
        let entry = self.resolve(key)?;
        let id = entry.config.id;
        let lock = self.lock_of(id);
        let _g = lock.lock();
        self.ensure_stopped(&entry, "delete it")?;
        self.store.delete(id)?;
        self.runtime.lock().remove(&id);
        log::info!("deleted {} ({id})", entry.config.name);
        self.emit(Event::MachineRemoved { id });
        Ok(())
    }

    /// Copies a stopped machine: its configuration and disks (full copies, or with
    /// `linked`, qcow2 images on top of the original's, which then must stay as they are),
    /// and its UEFI variables. It gets a new ID and new MAC addresses; the TPM is not copied.
    pub fn clone_machine(&self, key: &str, name: Option<String>, linked: bool) -> Result<MachineDetails> {
        let src = self.resolve(key)?;
        let lock = self.lock_of(src.config.id);
        let _g = lock.lock();
        self.ensure_stopped(&src, "copy it")?;
        let name = match name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()) {
            Some(n) => {
                self.unique_name(&n, None)?;
                n
            }
            None => self.free_name(&format!("{} copy", src.config.name)),
        };
        let mut c = src.config.clone();
        c.id = Uuid::new_v4();
        c.name = name;
        c.autostart = false;
        for (i, nic) in c.network.iter_mut().enumerate() {
            nic.mac = mac_from_uuid(c.id, i as u8);
        }
        let disks = std::mem::take(&mut c.disks);
        let dir = self.store.save(&c)?;
        let copied = (|| -> Result<Vec<Disk>> {
            let mut out = Vec::new();
            for (i, d) in disks.into_iter().enumerate() {
                let from = if d.path.is_absolute() { d.path.clone() } else { src.dir.join(&d.path) };
                if !from.exists() {
                    return Err(err(ErrorCode::NotFound, format!("the disk {} does not exist", from.display())));
                }
                let (format, name) = if linked { (DiskFormat::Qcow2, format!("disk{i}.qcow2")) } else { (d.format, format!("disk{i}.{}", d.format.as_str())) };
                images::copy(&from, d.format, &dir.join(&name), linked)?;
                out.push(Disk { path: name.into(), format, ..d });
            }
            Ok(out)
        })();
        match copied {
            Ok(d) => c.disks = d,
            Err(e) => {
                let _ = self.store.delete(c.id);
                return Err(e);
            }
        }
        for e in std::fs::read_dir(&src.dir).into_iter().flatten().flatten() {
            let n = e.file_name();
            if n.to_string_lossy().starts_with(crate::qemu::VARS_FILE) {
                let _ = std::fs::copy(e.path(), dir.join(&n));
            }
        }
        self.store.save(&c)?;
        let entry = self.store.load(c.id)?;
        self.emit(Event::MachineAdded { machine: self.summary(&entry) });
        Ok(self.details(&entry))
    }

    /// Adds a machine from a directory with a `vm.toml` (from another host, or a backup):
    /// it is copied into the library with a new ID.
    pub fn import(&self, dir: &Path) -> Result<MachineDetails> {
        let text =
            std::fs::read_to_string(dir.join(crate::store::CONFIG_FILE)).map_err(|e| err(ErrorCode::Io, format!("{}: {e}", dir.join("vm.toml").display())))?;
        let src = Entry { dir: dir.to_owned(), config: VmConfig::from_toml(&text).map_err(|e| err(ErrorCode::Invalid, e.to_string()))? };
        let mut c = src.config.clone();
        c.id = Uuid::new_v4();
        c.name = self.free_name(&c.name);
        for (i, nic) in c.network.iter_mut().enumerate() {
            nic.mac = mac_from_uuid(c.id, i as u8);
        }
        let new_dir = self.store.save(&c)?;
        let copied = (|| -> Result<()> {
            for e in std::fs::read_dir(dir).map_err(|e| err(ErrorCode::Io, e.to_string()))?.flatten() {
                let n = e.file_name();
                if n == crate::store::CONFIG_FILE || n == crate::store::BACKUP_FILE || n == ".lock" || !e.path().is_file() {
                    continue;
                }
                if c.disks.iter().any(|d| d.path == Path::new(&n)) {
                    let d = c.disks.iter().find(|d| d.path == Path::new(&n)).expect("found");
                    images::copy(&e.path(), d.format, &new_dir.join(&n), false)?;
                } else {
                    std::fs::copy(e.path(), new_dir.join(&n)).map_err(|e| err(ErrorCode::Io, e.to_string()))?;
                }
            }
            Ok(())
        })();
        if let Err(e) = copied {
            let _ = self.store.delete(c.id);
            return Err(e);
        }
        let entry = self.store.load(c.id)?;
        self.emit(Event::MachineAdded { machine: self.summary(&entry) });
        Ok(self.details(&entry))
    }

    // --- Running ---

    pub fn start(self: &Arc<Self>, key: &str) -> Result<MachineSummary> {
        if self.stopping.load(Ordering::SeqCst) {
            return Err(err(ErrorCode::State, "the engine is stopping"));
        }
        let entry = self.resolve(key)?;
        let id = entry.config.id;
        let lock = self.lock_of(id);
        let _g = lock.lock();
        if self.machine_of(id).is_some() {
            return Err(err(ErrorCode::State, format!("{} is already running", entry.config.name)));
        }
        {
            let mut rt = self.runtime.lock();
            let r = rt.entry(id).or_default();
            r.state = MachineState::Starting;
            r.last_error = None;
            r.notices.clear();
            r.machine = None;
        }
        self.emit_changed(id);
        let host = self.refresh_host_if_stale();
        let started = Machine::start(entry.clone(), &StartContext { install: &self.install, caps: &host.caps });
        match started {
            Ok((m, events)) => {
                log::info!("started {} with {} ({}, {})", entry.config.name, m.qemu_build.path.display(), m.qemu_build.version_text, m.accel.name());
                {
                    let mut rt = self.runtime.lock();
                    let r = rt.entry(id).or_default();
                    r.state = MachineState::Stopped;
                    r.notices = m.notices.clone();
                    r.started_at = Some(now_secs());
                    r.usage = Usage::default();
                    r.machine = Some(m.clone());
                }
                let engine = Arc::downgrade(self);
                let _ = std::thread::Builder::new().name("machine-events".into()).spawn(move || {
                    for e in events {
                        let Some(engine) = engine.upgrade() else { break };
                        engine.on_machine_event(id, e);
                    }
                });
                if entry.config.vr.show_in_headset {
                    let _ = self.headset(&id.to_string(), true);
                }
                for n in &m.notices {
                    self.notice(Some(id), NoticeLevel::Info, n.clone());
                }
                self.emit_changed(id);
                Ok(self.summary(&entry))
            }
            Err(e) => {
                let text = e.to_string();
                log::warn!("{} did not start: {text}", entry.config.name);
                {
                    let mut rt = self.runtime.lock();
                    let r = rt.entry(id).or_default();
                    r.state = MachineState::Stopped;
                    r.last_error = Some(text);
                }
                self.emit_changed(id);
                Err(e.into())
            }
        }
    }

    /// The host as probed at most a few seconds ago (a fix may just have been installed).
    fn refresh_host_if_stale(&self) -> Arc<HostState> {
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        let mut last = LAST.lock();
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return self.host();
        }
        *last = Some(Instant::now());
        drop(last);
        self.refresh_host()
    }

    fn on_machine_event(&self, id: Uuid, e: MachineEvent) {
        match e {
            MachineEvent::Running | MachineEvent::Paused | MachineEvent::GuestChanged => self.emit_changed(id),
            MachineEvent::Stopped { error } => {
                let name = self.store.load(id).map(|e| e.config.name).unwrap_or_default();
                {
                    let mut rt = self.runtime.lock();
                    if let Some(r) = rt.get_mut(&id) {
                        r.machine = None;
                        r.state = MachineState::Stopped;
                        r.started_at = None;
                        r.usage = Usage::default();
                        if let Some(v) = r.headset.take() {
                            v.stop();
                        }
                        r.last_error = error.clone();
                    }
                }
                match &error {
                    Some(e) => {
                        log::warn!("{name} stopped: {e}");
                        self.notice(Some(id), NoticeLevel::Error, format!("{name} stopped: {e}"));
                    }
                    None => log::info!("{name} stopped"),
                }
                self.emit_changed(id);
            }
            MachineEvent::Clipboard(text) => self.emit(Event::Clipboard { id, text }),
            MachineEvent::Notice(text) => {
                if let Some(r) = self.runtime.lock().get_mut(&id) {
                    r.notices.push(text.clone());
                }
                self.notice(Some(id), NoticeLevel::Warning, text);
                self.emit_changed(id);
            }
        }
    }

    pub fn stop(&self, p: &StopParams) -> Result<MachineSummary> {
        let (entry, m) = self.running(&p.id)?;
        let timeout = Duration::from_secs(p.timeout_s.unwrap_or(self.settings.shutdown_timeout_s).max(1));
        match (p.mode, p.wait) {
            (StopMode::PowerOff, _) => m.force_off(),
            (StopMode::Shutdown, true) => {
                if !m.shutdown_and_wait(timeout) {
                    self.notice(Some(entry.config.id), NoticeLevel::Warning, format!("{} did not shut down in time and was turned off.", entry.config.name));
                }
            }
            (StopMode::Shutdown, false) => {
                if m.state() == RunState::Paused {
                    m.resume()?;
                }
                m.shutdown()?;
            }
        }
        if p.wait || p.mode == StopMode::PowerOff {
            // The machine's events thread records the end; wait for it briefly.
            let deadline = Instant::now() + Duration::from_secs(5);
            while self.machine_of(entry.config.id).is_some() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        self.emit_changed(entry.config.id);
        Ok(self.summary(&entry))
    }

    pub fn reboot(&self, key: &str) -> Result<()> {
        let (_, m) = self.running(key)?;
        m.reboot().map_err(Into::into)
    }

    pub fn reset(&self, key: &str) -> Result<()> {
        let (_, m) = self.running(key)?;
        m.reset().map_err(Into::into)
    }

    pub fn pause(&self, key: &str) -> Result<()> {
        let (_, m) = self.running(key)?;
        m.pause().map_err(Into::into)
    }

    pub fn resume(&self, key: &str) -> Result<()> {
        let (_, m) = self.running(key)?;
        m.resume().map_err(Into::into)
    }

    pub fn keys(&self, key: &str, codes: &[u16]) -> Result<()> {
        let (_, m) = self.running(key)?;
        m.key_combo(codes);
        Ok(())
    }

    pub fn type_text(&self, key: &str, text: &str) -> Result<usize> {
        let (_, m) = self.running(key)?;
        Ok(m.type_text(text))
    }

    /// The screen as a PNG.
    pub fn screenshot(&self, key: &str) -> Result<(u32, u32, Vec<u8>)> {
        let (entry, m) = self.running(key)?;
        let (w, h, bgra) = m.screenshot().ok_or_else(|| err(ErrorCode::State, format!("{} shows no picture yet", entry.config.name)))?;
        Ok((w, h, encode_png(w, h, &bgra).map_err(|e| err(ErrorCode::Internal, e))?))
    }

    pub fn set_clipboard(&self, key: &str, text: &str) -> Result<()> {
        let (_, m) = self.running(key)?;
        m.set_clipboard(text);
        Ok(())
    }

    pub fn resize_display(&self, key: &str, width: u32, height: u32, scale_permille: u32) -> Result<bool> {
        let (_, m) = self.running(key)?;
        Ok(m.resize_display(width.clamp(320, 16384), height.clamp(200, 16384), scale_permille))
    }

    pub fn display(&self, key: &str) -> Result<(Entry, Arc<Machine>, Arc<Display>)> {
        let (entry, m) = self.running(key)?;
        let d = m.display.clone().ok_or_else(|| err(ErrorCode::State, format!("{} shows its screen in QEMU's window, or has none", entry.config.name)))?;
        Ok((entry, m, d))
    }

    fn parse_usb(id: &str) -> Result<(u16, u16)> {
        parse_usb_id(id).ok_or_else(|| err(ErrorCode::Invalid, format!("{id} is not a USB ID (vvvv:pppp)")))
    }

    pub fn usb_attach(&self, key: &str, id: &str) -> Result<()> {
        let (v, p) = Self::parse_usb(id)?;
        let (entry, m) = self.running(key)?;
        if m.usb_attached(v, p) {
            return Err(err(ErrorCode::State, format!("{id} is already plugged into {}", entry.config.name)));
        }
        m.attach_usb(v, p)?;
        self.emit_changed(entry.config.id);
        Ok(())
    }

    pub fn usb_detach(&self, key: &str, id: &str) -> Result<()> {
        let (v, p) = Self::parse_usb(id)?;
        let (entry, m) = self.running(key)?;
        m.detach_usb(v, p)?;
        self.emit_changed(entry.config.id);
        Ok(())
    }

    /// Puts an ISO in CD drive `index` (or ejects it, with `None`), and keeps it in the
    /// configuration. A new drive is added when `index` is one past the last (stopped
    /// machines only).
    pub fn media(&self, key: &str, index: usize, path: Option<PathBuf>) -> Result<()> {
        let entry = self.resolve(key)?;
        let lock = self.lock_of(entry.config.id);
        let _g = lock.lock();
        let mut c = entry.config.clone();
        let path = match path {
            Some(p) => {
                let p = std::path::absolute(&p).map_err(|e| err(ErrorCode::Io, e.to_string()))?;
                if !p.exists() {
                    return Err(err(ErrorCode::NotFound, format!("{} does not exist", p.display())));
                }
                Some(p)
            }
            None => None,
        };
        let running = self.machine_of(c.id);
        if index > c.cdroms.len() || (index == c.cdroms.len() && path.is_none()) {
            return Err(err(ErrorCode::NotFound, format!("{} has no CD drive {index}", c.name)));
        }
        if let Some(m) = &running {
            if index == c.cdroms.len() {
                return Err(err(ErrorCode::State, "a CD drive can be added only while the machine is shut down"));
            }
            m.change_media(index, path.as_deref())?;
            if let Some(p) = path {
                c.cdroms[index] = p;
            }
            // An ejected drive stays in a running machine; the configuration keeps the ISO
            // until the drive is removed while it is shut down.
        } else {
            match path {
                Some(p) if index == c.cdroms.len() => c.cdroms.push(p),
                Some(p) => c.cdroms[index] = p,
                None => {
                    c.cdroms.remove(index);
                }
            }
        }
        self.store.save(&c)?;
        self.emit_changed(c.id);
        Ok(())
    }

    pub fn disk_add(&self, p: &DiskAddParams) -> Result<MachineDetails> {
        let entry = self.resolve(&p.id)?;
        let lock = self.lock_of(entry.config.id);
        let _g = lock.lock();
        self.ensure_stopped(&entry, "add a disk")?;
        let mut c = entry.config.clone();
        let bus = p.bus.unwrap_or(match c.os {
            GuestOs::Linux => DiskBus::Virtio,
            GuestOs::Windows => DiskBus::Nvme,
            GuestOs::Other => DiskBus::Sata,
        });
        let disk = if let Some(existing) = &p.existing {
            let existing = std::path::absolute(existing).map_err(|e| err(ErrorCode::Io, e.to_string()))?;
            let info = images::info(&existing)?;
            let format = match info.format.as_str() {
                "raw" => DiskFormat::Raw,
                "qcow2" => DiskFormat::Qcow2,
                other => return Err(err(ErrorCode::Invalid, format!("{} is a {other} image: convert it to qcow2 first", existing.display()))),
            };
            Disk { path: existing, format, bus, cache: DiskCache::None, discard: true, readonly: false, queues: 0 }
        } else {
            if p.size_gib == 0 {
                return Err(err(ErrorCode::Invalid, "give the new disk's size"));
            }
            let format = p.format.unwrap_or(DiskFormat::Qcow2);
            let name = (0..).map(|i| PathBuf::from(format!("disk{i}.{}", format.as_str()))).find(|n| !entry.dir.join(n).exists()).expect("a free name");
            images::create(&entry.dir.join(&name), p.size_gib, format)?;
            Disk { path: name, format, bus, cache: DiskCache::None, discard: true, readonly: false, queues: 0 }
        };
        c.disks.push(disk);
        if let Err(e) = c.validate() {
            return Err(err(ErrorCode::Invalid, e.to_string()));
        }
        self.store.save(&c)?;
        self.emit_changed(c.id);
        Ok(self.details(&self.store.load(c.id)?))
    }

    pub fn disk_resize(&self, key: &str, index: usize, size_gib: u64) -> Result<()> {
        let entry = self.resolve(key)?;
        let lock = self.lock_of(entry.config.id);
        let _g = lock.lock();
        let d = entry.config.disks.get(index).ok_or_else(|| err(ErrorCode::NotFound, format!("{} has no disk {index}", entry.config.name)))?;
        let path = if d.path.is_absolute() { d.path.clone() } else { entry.dir.join(&d.path) };
        match self.machine_of(entry.config.id) {
            Some(m) => {
                let current = images::info(&path)?.virtual_size;
                if size_gib << 30 < current {
                    return Err(err(ErrorCode::Invalid, "a disk can only grow"));
                }
                m.resize_disk(index, size_gib << 30)?;
            }
            None => images::grow(&path, d.format, size_gib)?,
        }
        self.emit_changed(entry.config.id);
        Ok(())
    }

    pub fn disk_remove(&self, key: &str, index: usize, delete_file: bool) -> Result<()> {
        let entry = self.resolve(key)?;
        let lock = self.lock_of(entry.config.id);
        let _g = lock.lock();
        self.ensure_stopped(&entry, "remove a disk")?;
        let mut c = entry.config.clone();
        if index >= c.disks.len() {
            return Err(err(ErrorCode::NotFound, format!("{} has no disk {index}", c.name)));
        }
        let d = c.disks.remove(index);
        self.store.save(&c)?;
        // Only an image inside the machine's directory is deleted; one elsewhere is the user's.
        if delete_file && !d.path.is_absolute() {
            let _ = std::fs::remove_file(entry.dir.join(&d.path));
        }
        self.emit_changed(c.id);
        Ok(())
    }

    // --- Snapshots ---

    fn qcow2_disks(entry: &Entry) -> Vec<(usize, PathBuf)> {
        entry
            .config
            .disks
            .iter()
            .enumerate()
            .filter(|(_, d)| d.format == DiskFormat::Qcow2 && !d.readonly)
            .map(|(i, d)| (i, if d.path.is_absolute() { d.path.clone() } else { entry.dir.join(&d.path) }))
            .collect()
    }

    fn snapshot_dir(entry: &Entry, name: &str) -> PathBuf {
        let safe: String = name.chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
        entry.dir.join(".snapshots").join(safe)
    }

    pub fn snapshots(&self, key: &str) -> Result<Vec<Snapshot>> {
        let entry = self.resolve(key)?;
        let mut out: Vec<Snapshot> = Vec::new();
        for (i, path) in Self::qcow2_disks(&entry) {
            let Ok(info) = images::info(&path) else { continue };
            for (name, created) in info.snapshots {
                match out.iter_mut().find(|s| s.name == name) {
                    Some(s) => s.disks.push(i),
                    None => out.push(Snapshot { name, created, disks: vec![i] }),
                }
            }
        }
        out.sort_by_key(|s| s.created);
        Ok(out)
    }

    /// Snapshots every qcow2 disk of a stopped machine, and keeps its UEFI variables beside.
    pub fn snapshot_create(&self, key: &str, name: &str) -> Result<Snapshot> {
        let entry = self.resolve(key)?;
        let lock = self.lock_of(entry.config.id);
        let _g = lock.lock();
        self.ensure_stopped(&entry, "take a snapshot")?;
        if !images::valid_snapshot_name(name) {
            return Err(err(ErrorCode::Invalid, "a snapshot name has letters, digits, spaces and . _ - : (up to 64)"));
        }
        let disks = Self::qcow2_disks(&entry);
        if disks.is_empty() {
            return Err(err(ErrorCode::State, "the machine has no qcow2 disk to take a snapshot of"));
        }
        if self.snapshots(key)?.iter().any(|s| s.name == name) {
            return Err(err(ErrorCode::Invalid, format!("there is already a snapshot called {name:?}")));
        }
        let mut done: Vec<(usize, PathBuf)> = Vec::new();
        for (i, path) in &disks {
            if let Err(e) = images::snapshot_create(path, name) {
                for (_, p) in &done {
                    let _ = images::snapshot_delete(p, name);
                }
                return Err(e.into());
            }
            done.push((*i, path.clone()));
        }
        let keep = Self::snapshot_dir(&entry, name);
        if std::fs::create_dir_all(&keep).is_ok() {
            for e in std::fs::read_dir(&entry.dir).into_iter().flatten().flatten() {
                if e.file_name().to_string_lossy().starts_with(crate::qemu::VARS_FILE) {
                    let _ = std::fs::copy(e.path(), keep.join(e.file_name()));
                }
            }
        }
        self.emit_changed(entry.config.id);
        Ok(Snapshot { name: name.to_owned(), created: now_secs(), disks: done.into_iter().map(|(i, _)| i).collect() })
    }

    pub fn snapshot_revert(&self, key: &str, name: &str) -> Result<()> {
        let entry = self.resolve(key)?;
        let lock = self.lock_of(entry.config.id);
        let _g = lock.lock();
        self.ensure_stopped(&entry, "go back to a snapshot")?;
        let snap =
            self.snapshots(key)?.into_iter().find(|s| s.name == name).ok_or_else(|| err(ErrorCode::NotFound, format!("no snapshot is called {name:?}")))?;
        for (i, path) in Self::qcow2_disks(&entry) {
            if snap.disks.contains(&i) {
                images::snapshot_apply(&path, name)?;
            }
        }
        let keep = Self::snapshot_dir(&entry, name);
        for e in std::fs::read_dir(&keep).into_iter().flatten().flatten() {
            let _ = std::fs::copy(e.path(), entry.dir.join(e.file_name()));
        }
        self.emit_changed(entry.config.id);
        Ok(())
    }

    pub fn snapshot_delete(&self, key: &str, name: &str) -> Result<()> {
        let entry = self.resolve(key)?;
        let lock = self.lock_of(entry.config.id);
        let _g = lock.lock();
        self.ensure_stopped(&entry, "delete a snapshot")?;
        let snap =
            self.snapshots(key)?.into_iter().find(|s| s.name == name).ok_or_else(|| err(ErrorCode::NotFound, format!("no snapshot is called {name:?}")))?;
        for (i, path) in Self::qcow2_disks(&entry) {
            if snap.disks.contains(&i) {
                images::snapshot_delete(&path, name)?;
            }
        }
        let _ = std::fs::remove_dir_all(Self::snapshot_dir(&entry, name));
        self.emit_changed(entry.config.id);
        Ok(())
    }

    // --- Diagnostics ---

    /// The last `lines` lines of QEMU's log of the machine's current or last run.
    pub fn log(&self, key: &str, lines: usize) -> Result<String> {
        let entry = self.resolve(key)?;
        let path = entry.dir.join("logs/qemu.log");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        Ok(all[all.len().saturating_sub(lines.max(1))..].join("\n"))
    }

    /// The QEMU command line the machine would start with now, and what it would start
    /// without.
    pub fn command_line(&self, key: &str) -> Result<(Vec<String>, Vec<String>)> {
        let entry = self.resolve(key)?;
        let host = self.host();
        let plan = machine::plan(&entry, &StartContext { install: &self.install, caps: &host.caps })?;
        let mut args = vec![plan.build.path.to_string_lossy().into_owned()];
        args.extend(plan.launch.args);
        Ok((args, plan.adapted.notices))
    }

    pub fn headset(&self, key: &str, show: bool) -> Result<()> {
        let (entry, m) = self.running(key)?;
        let id = entry.config.id;
        let mut rt = self.runtime.lock();
        let r = rt.entry(id).or_default();
        if !show {
            if let Some(v) = r.headset.take() {
                v.stop();
            }
        } else if r.headset.is_none() {
            let d = m.display_source().ok_or_else(|| err(ErrorCode::State, "the machine shows its screen in QEMU's window: the headset cannot show it"))?;
            if vcube_xr::active_runtime().is_none() {
                return Err(err(ErrorCode::Host, "no OpenXR runtime is active (Monado, SteamVR, WiVRn…)"));
            }
            r.headset = Some(vcube_xr::Viewer::start(Arc::new(HeadsetFrames(d)), &entry.config.name, vcube_xr::ViewerOptions::default()));
        }
        drop(rt);
        self.emit_changed(id);
        Ok(())
    }

    // --- The host ---

    pub fn host_report(&self, refresh: bool) -> HostReport {
        let host = if refresh { self.refresh_host() } else { self.host() };
        host_report(&host, &self.install)
    }

    pub fn host_devices(&self) -> HostDevices {
        host_devices()
    }

    /// Runs the fixes `ids` (from `host.info`), packages all at once so the user is asked
    /// once, then probes the host again.
    pub fn host_fix(&self, ids: &[String]) -> Result<FixResult> {
        let host = self.host();
        let mut packages: Vec<String> = Vec::new();
        let mut groups: Vec<Fix> = Vec::new();
        let mut relogin = false;
        for id in ids {
            let need = Need::from_id(id).ok_or_else(|| err(ErrorCode::BadRequest, format!("no fix is called {id:?}")))?;
            let Some(fix) = deps::fix(need, &host.distro, host.installer.as_ref()) else { continue };
            relogin |= fix.relogin;
            if fix.packages.is_empty() {
                groups.push(fix);
            } else {
                for p in fix.packages {
                    if !packages.contains(&p) {
                        packages.push(p);
                    }
                }
            }
        }
        let mut output = String::new();
        let task = "host.fix".to_owned();
        if !packages.is_empty() {
            self.emit(Event::Progress { task: task.clone(), text: format!("Installing {}", packages.join(", ")), fraction: None, done: false });
            let fix = Fix { id: "packages".into(), packages, ..Default::default() };
            let result = deps::run(&fix, host.installer.as_ref());
            match result {
                Ok(o) => output.push_str(&o),
                Err(e) => {
                    self.emit(Event::Progress { task, text: e.clone(), fraction: None, done: true });
                    self.refresh_host();
                    self.emit(Event::HostChanged);
                    return Err(err(if e.contains("authorization") { ErrorCode::Denied } else { ErrorCode::Host }, e));
                }
            }
        }
        for g in groups {
            match deps::run(&g, host.installer.as_ref()) {
                Ok(o) => output.push_str(&o),
                Err(e) => return Err(err(if e.contains("authorization") { ErrorCode::Denied } else { ErrorCode::Host }, e)),
            }
        }
        self.emit(Event::Progress { task, text: "Done".into(), fraction: Some(1.0), done: true });
        self.refresh_host();
        self.emit(Event::HostChanged);
        Ok(FixResult { ok: true, output, relogin })
    }

    // --- The engine's life ---

    /// Starts the machines that start with the engine.
    pub fn autostart(self: &Arc<Self>) {
        for e in self.store.list() {
            if e.config.autostart {
                let engine = self.clone();
                let _ = std::thread::Builder::new().name("autostart".into()).spawn(move || {
                    if let Err(err) = engine.start(&e.config.id.to_string()) {
                        log::warn!("{} did not start with the engine: {err}", e.config.name);
                    }
                });
            }
        }
    }

    /// Shuts every machine down (turning off those that take longer than the settings
    /// allow), for the engine to exit.
    pub fn shutdown_all(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let machines: Vec<Arc<Machine>> = self.runtime.lock().values().filter_map(|r| r.machine.clone()).filter(|m| !m.is_stopped()).collect();
        let timeout = Duration::from_secs(self.settings.shutdown_timeout_s.max(1));
        std::thread::scope(|s| {
            for m in &machines {
                s.spawn(move || {
                    log::info!("shutting {} down", m.entry.config.name);
                    m.shutdown_and_wait(timeout);
                });
            }
        });
    }
}

/// BGRA to a PNG.
pub fn encode_png(w: u32, h: u32, bgra: &[u8]) -> std::result::Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn capability(id: &str, available: bool, detail: impl Into<String>, fix: Option<Fix>) -> Capability {
    Capability { id: id.into(), available, detail: detail.into(), fix: if available { None } else { fix } }
}

fn host_report(host: &HostState, install: &Install) -> HostReport {
    let caps = &host.caps;
    let fix = |n: Need| deps::fix(n, &host.distro, host.installer.as_ref());
    let any = |f: &dyn Fn(&host::QemuBuild) -> bool| caps.qemus.iter().any(f);
    let render = host::media::default_render_node();
    let nodes = host::media::render_nodes();
    let firmwares = caps.qemu().map(|q| host::firmware::list(&host::firmware::descriptor_dirs(Some(&q.path)), caps.arch)).unwrap_or_default();
    let mut list = Vec::new();

    list.push(capability(
        "qemu",
        !caps.qemus.is_empty(),
        match caps.qemu() {
            Some(q) => format!("QEMU {} ({})", q.version_text, q.path.display()),
            None => "QEMU is not installed.".into(),
        },
        fix(Need::Qemu),
    ));
    list.push(capability(
        "kvm",
        caps.kvm,
        if caps.kvm {
            "Machines run at the host CPU's speed.".to_owned()
        } else if caps.kvm_present {
            "/dev/kvm cannot be opened by this user: machines run in software emulation, much slower.".to_owned()
        } else {
            "No KVM: turn on virtualization (VT-x or AMD-V) in the firmware. Machines run in software emulation, much slower.".to_owned()
        },
        if caps.kvm_present { fix(Need::Kvm) } else { None },
    ));
    let gl = any(&|q| q.features.virgl && q.features.has_display("egl-headless"));
    let node_ok = render.is_some();
    list.push(capability(
        "3d",
        gl && node_ok,
        if gl && node_ok {
            "OpenGL for Linux guests through virglrenderer, on the host's GPU.".to_owned()
        } else if !gl {
            "No QEMU on this host has virglrenderer and off-screen rendering: guests get the Basic GPU.".to_owned()
        } else {
            "No GPU render node can be opened by this user: guests get the Basic GPU.".to_owned()
        },
        if !gl {
            fix(Need::Graphics3d)
        } else if nodes.is_empty() {
            None
        } else {
            fix(Need::RenderNode)
        },
    ));
    let venus = any(&|q| q.features.venus);
    list.push(capability(
        "venus",
        venus,
        if venus { "Vulkan for Linux guests (Venus)." } else { "No QEMU here has Venus: Linux guests get OpenGL but no Vulkan." },
        fix(Need::Graphics3d),
    ));
    let cube = any(&|q| q.features.vfio_user);
    list.push(capability(
        "cube",
        cube,
        if cube {
            "The CUBE device: guest agent, shared clipboard, display resizing, clean shutdowns."
        } else {
            "No QEMU here has a vfio-user client (QEMU 10.1 or later): no guest agent."
        },
        fix(Need::QemuNewer),
    ));
    list.push(capability(
        "uefi",
        !firmwares.is_empty(),
        if firmwares.is_empty() { "No UEFI firmware: x86 machines boot with BIOS.".to_owned() } else { format!("{} UEFI firmware builds.", firmwares.len()) },
        fix(Need::Uefi),
    ));
    let sb = firmwares.iter().any(|f| f.secure_boot);
    list.push(capability("secure-boot", sb, if sb { "Secure Boot, which Windows 11 needs." } else { "No UEFI firmware with Secure Boot." }, fix(Need::Uefi)));
    list.push(capability(
        "tpm",
        caps.swtpm.is_some(),
        if caps.swtpm.is_some() { "An emulated TPM 2.0 (swtpm), which Windows 11 needs." } else { "swtpm is not installed: no TPM." },
        fix(Need::Tpm),
    ));
    let slirp = any(&|q| q.features.has_netdev("user"));
    let passt = caps.passt.is_some();
    list.push(capability(
        "network",
        passt,
        if passt {
            "User networking through passt: fast, and no privileges."
        } else if slirp {
            "passt is not installed: user networking goes through QEMU's slower slirp."
        } else {
            "Neither passt nor slirp: machines have no user networking."
        },
        fix(Need::Passt),
    ));
    let sound = any(&|q| q.features.audio_drivers.iter().any(|d| matches!(d.as_str(), "pipewire" | "pa" | "alsa")));
    list.push(capability(
        "sound",
        sound,
        if sound { "Sound through PipeWire, PulseAudio or ALSA." } else { "No QEMU here has a sound driver for this desktop: guests are muted." },
        fix(Need::Sound),
    ));
    let gtk = any(&|q| q.features.has_display("gtk"));
    list.push(capability(
        "qemu-window",
        gtk,
        if gtk { "QEMU's own window (zero-copy 3D)." } else { "QEMU's own window is not available (no GTK display)." },
        fix(Need::QemuWindow),
    ));
    list.push(capability(
        "qemu-img",
        caps.qemu_img.is_some(),
        if caps.qemu_img.is_some() { "Disk images, snapshots and copies." } else { "qemu-img is not installed: disks cannot be created." },
        fix(Need::QemuImg),
    ));
    list.push(capability(
        "passthrough",
        caps.iommu,
        if caps.iommu {
            "PCI devices (GPUs…) can be passed through."
        } else {
            "The IOMMU is off: turn on VT-d or AMD-Vi in the firmware, and boot with intel_iommu=on or amd_iommu=on."
        },
        None,
    ));
    list.push(capability(
        "vhost-net",
        caps.vhost_net,
        if caps.vhost_net { "Fast tap networking in the kernel." } else { "/dev/vhost-net cannot be opened: tap networking is slower." },
        None,
    ));
    list.push(capability(
        "guest-tools",
        install.tools_iso.is_some(),
        match &install.tools_iso {
            Some(p) => format!("The guest tools CD: {}", p.display()),
            None => "The guest tools CD (cube-guest-tools.iso) was not found: put it in /usr/share/virtualcube or beside vcubed.".into(),
        },
        None,
    ));

    let (cpu_model, kernel) = (
        std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|t| t.lines().find_map(|l| l.strip_prefix("model name").map(|r| r.trim_start_matches([' ', '\t', ':']).to_owned())))
            .unwrap_or_default(),
        std::fs::read_to_string("/proc/sys/kernel/osrelease").map(|s| s.trim().to_owned()).unwrap_or_default(),
    );
    HostReport {
        arch: caps.arch.name().into(),
        cpus: caps.cpus,
        cpu_model,
        memory_mib: caps.memory_mib,
        kernel,
        distro: host.distro.name.clone(),
        qemu: caps
            .qemus
            .iter()
            .enumerate()
            .map(|(i, q)| QemuInfo { path: q.path.clone(), version: q.version_text.clone(), features: q.feature_names(), preferred: i == 0 })
            .collect(),
        capabilities: list,
        firmware: firmwares.iter().map(|f| if f.description.is_empty() { f.code.display().to_string() } else { f.description.clone() }).collect(),
        hugepages_free_mib: caps.hugepages.0 * 2,
        hugepages_total_mib: caps.hugepages.1 * 2,
        tools_iso: install.tools_iso.clone(),
        xr_runtime: vcube_xr::active_runtime().map(|r| r.name),
        package_manager: host.installer.as_ref().map(|i| i.name().to_owned()),
    }
}

/// Whether a GPU drives one of the host's screens now.
fn drives_a_screen(address: &str) -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else { return false };
    entries.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        // card0-HDMI-A-1: a connector.
        name.contains('-')
            && name.starts_with("card")
            && std::fs::read_to_string(e.path().join("status")).is_ok_and(|s| s.trim() == "connected")
            && std::fs::canonicalize(e.path().join("device")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).as_deref()
                == Some(address)
    })
}

fn host_devices() -> HostDevices {
    let pci = host::pci::list()
        .into_iter()
        .map(|d| {
            let address = d.address.to_string();
            let vfio = d.bound_to_vfio();
            // Storage controllers and GPUs with a screen are what the host can least lose.
            let in_use = !vfio && d.driver.is_some() && ((d.is_gpu() && drives_a_screen(&address)) || d.class >> 16 == 0x01);
            PciDeviceInfo {
                name: d.display_name(),
                vendor_id: d.vendor,
                device_id: d.device,
                class: d.class,
                driver: d.driver.clone(),
                iommu_group: d.iommu_group,
                is_gpu: d.is_gpu(),
                vfio,
                in_use,
                address,
            }
        })
        .collect();
    let usb = host::usb::list()
        .into_iter()
        .filter(|d| !d.is_hub())
        .map(|d| UsbDeviceInfo {
            id: d.id(),
            port: d.port_id(),
            name: d.display_name(),
            is_hub: d.is_hub(),
            vr: host::vr::classify_usb(d.vendor, d.product).is_some(),
        })
        .collect();
    let cameras = host::media::cameras().into_iter().map(|c| CameraInfo { path: c.path, name: c.name }).collect();
    let render_nodes = host::media::render_nodes()
        .into_iter()
        .map(|n| RenderNodeInfo {
            usable: host::accessible(&n.path),
            name: if n.driver.is_empty() { n.path.display().to_string() } else { n.driver.clone() },
            path: n.path,
        })
        .collect();
    let (mut bridges, mut taps) = (Vec::new(), Vec::new());
    for e in std::fs::read_dir("/sys/class/net").into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if e.path().join("bridge").is_dir() {
            bridges.push(name);
        } else if e.path().join("tun_flags").exists() {
            taps.push(name);
        }
    }
    bridges.sort();
    taps.sort();
    HostDevices { pci, usb, cameras, render_nodes, bridges, taps }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_needed_only_for_hardware() {
        let a = VmConfig::new("a", GuestOs::Linux);
        let mut b = a.clone();
        b.name = "b".into();
        b.description = "x".into();
        b.autostart = true;
        assert!(!needs_restart(&a, &b));
        b.memory.size_mib *= 2;
        assert!(needs_restart(&a, &b));
    }

    #[test]
    fn addresses_ipv4_first() {
        assert_eq!(sorted_addresses("fe80::1,2001:db8::5, 192.168.0.4"), ["192.168.0.4", "2001:db8::5", "fe80::1"]);
    }

    #[test]
    fn png_encodes() {
        let png = encode_png(2, 1, &[0, 0, 255, 255, 0, 255, 0, 255]).unwrap();
        assert_eq!(&png[1..4], b"PNG");
    }

    #[test]
    fn default_sizes() {
        let mut caps = HostCapabilities {
            arch: host::Arch::X86_64,
            kvm: true,
            kvm_present: true,
            iommu: false,
            qemus: Vec::new(),
            swtpm: None,
            passt: None,
            qemu_img: None,
            hugepages: (0, 0),
            vhost_net: false,
            cpus: 16,
            memory_mib: 32768,
        };
        assert_eq!(default_size(&caps, GuestOs::Linux), (8, 8192));
        caps.cpus = 2;
        caps.memory_mib = 4096;
        assert_eq!(default_size(&caps, GuestOs::Windows), (2, 3072));
    }
}
