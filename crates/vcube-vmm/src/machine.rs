//! A running virtual machine: QEMU and its sidecars, the CUBE device and the guest agent,
//! the display, and the controls.

use crate::cube_device::{self, CubeEvent, CubeHost};
use crate::qmp::{Qmp, QmpEvent};
use crate::rfb::{Display, RfbClient};
use crate::{camera, helper};
use cube_protocol::message::{OsFamily, PowerAction, Role};
use cube_protocol::{Message, PROTOCOL_VERSION, features};
use parking_lot::Mutex;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use vcube_core::adapt;
use vcube_core::config::{DisplayMode, GpuMode};
use vcube_core::host::{self, firmware};
use vcube_core::qemu::{self, LaunchInputs, RunPaths};
use vcube_core::store::Entry;

/// Something that happened to a machine, for the UI.
#[derive(Clone, Debug, PartialEq)]
pub enum MachineEvent {
    Running,
    Paused,
    /// QEMU exited; the text says why when it failed.
    Stopped {
        error: Option<String>,
    },
    /// The guest agent connected, or sent news about the guest.
    GuestChanged,
    /// The guest's clipboard changed.
    Clipboard(String),
    /// Something the user should know: a part of the configuration this host cannot give
    /// the machine, which it started without.
    Notice(String),
}

/// What the guest agent told about the guest.
#[derive(Clone, Debug, Default)]
pub struct GuestStatus {
    pub connected: bool,
    pub software: String,
    pub features: u64,
    pub os: Option<OsFamily>,
    pub os_name: String,
    pub kernel: String,
    pub hostname: String,
    pub addresses: String,
    pub gpu_apis: u32,
    pub gpu_renderer: String,
    pub gpu_driver: String,
    pub logged_in: bool,
    pub locked: bool,
    pub last_heartbeat: Option<Instant>,
}

/// Where VirtualCUBE's installed files are.
pub struct Install {
    /// The guest tools ISO.
    pub tools_iso: Option<PathBuf>,
}

impl Install {
    /// Next to the executable (`../share/virtualcube`, for a tarball or a build tree) or in
    /// the system's share directories.
    pub fn detect() -> Self {
        let exe_share = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.parent()?.join("share/virtualcube")));
        let candidates = exe_share.into_iter().chain(["/usr/local/share/virtualcube".into(), "/usr/share/virtualcube".into()]);
        let tools_iso = candidates.map(|d: PathBuf| d.join("cube-guest-tools.iso")).find(|p| p.is_file());
        Self { tools_iso }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Config(#[from] vcube_core::Error),
    #[error("{0}")]
    Host(String),
    #[error("{what}: {source}")]
    Io { what: String, source: std::io::Error },
    #[error(transparent)]
    Qmp(#[from] crate::qmp::QmpError),
}

fn io_err(what: impl Into<String>) -> impl FnOnce(std::io::Error) -> StartError {
    let what = what.into();
    move |source| StartError::Io { what, source }
}

/// A running machine.
pub struct Machine {
    pub entry: Entry,
    pub run: RunPaths,
    qemu: Mutex<Option<Child>>,
    sidecars: Mutex<Vec<Child>>,
    pub qmp: Qmp,
    pub cube: Option<CubeHost>,
    pub guest: Mutex<GuestStatus>,
    /// The screen: from QEMU's display, or captured by the guest agent.
    pub display: Mutex<Option<Arc<Display>>>,
    pub rfb: Mutex<Option<Arc<RfbClient>>>,
    events: crossbeam_channel::Sender<MachineEvent>,
    stopped: AtomicBool,
    /// VirtualCUBE asked QEMU to quit: how it exits then is not the user's concern (some
    /// QEMU builds crash while tearing down).
    quit_requested: AtomicBool,
    /// The clipboard text last exchanged, so a change is not echoed back.
    clipboard: Mutex<String>,
}

/// The longest socket path the runtime directory may hold: a Unix socket's path has at most
/// 107 bytes, and the longest name in it is `cube.sock`.
const MAX_SOCKET_DIR: usize = 107 - "/cube.sock".len();

/// The runtime directory of a machine: `$XDG_RUNTIME_DIR/virtualcube/<id>`, or, when that
/// path is too long for the sockets in it (a long `XDG_RUNTIME_DIR`, or none and a long
/// `TMPDIR`), `/tmp/vcube-<uid>/<id, shortened>`, a directory only this user can enter.
pub fn run_dir(id: uuid::Uuid) -> PathBuf {
    let preferred = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir).join("virtualcube").join(id.to_string());
    if preferred.as_os_str().len() <= MAX_SOCKET_DIR {
        return preferred;
    }
    short_run_dir(id).unwrap_or(preferred)
}

fn short_run_dir(id: uuid::Uuid) -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    let parent = PathBuf::from(format!("/tmp/vcube-{uid}"));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&parent);
    // /tmp is shared: use the directory only if it is a real directory of this user's that
    // nobody else can enter, not something another user put there.
    let meta = std::fs::symlink_metadata(&parent).ok()?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        log::warn!("{} is not a private directory of this user's; not using it", parent.display());
        return None;
    }
    Some(parent.join(&id.simple().to_string()[..16]))
}

fn wait_for_socket(path: &Path, child: &mut Child, timeout: Duration) -> Result<(), StartError> {
    let deadline = Instant::now() + timeout;
    while !path.exists() {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(StartError::Host(format!("{} exited with {status} before it was ready", path.display())));
        }
        if Instant::now() > deadline {
            return Err(StartError::Host(format!("timed out waiting for {}", path.display())));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Pins each thread of `threads` to the host CPU of the same index in `cpus`.
fn pin(threads: &[i32], cpus: &[u32]) {
    for (&tid, &cpu) in threads.iter().zip(cpus) {
        // SAFETY: a cpu_set_t on the stack, filled by the libc macros.
        let ok = unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            libc::CPU_SET(cpu as usize, &mut set);
            libc::sched_setaffinity(tid, std::mem::size_of::<libc::cpu_set_t>(), &set) == 0
        };
        if !ok {
            log::warn!("cannot pin thread {tid} to CPU {cpu}: {}", std::io::Error::last_os_error());
        }
    }
}

/// The threads of a process whose names start with `prefix` (QEMU names its threads with
/// `debug-threads=on`: "CPU 0/KVM", "IO io0", "worker").
fn threads_named(pid: u32, prefix: &str) -> Vec<i32> {
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/task")) else { return Vec::new() };
    entries
        .flatten()
        .filter_map(|e| {
            let tid: i32 = e.file_name().to_str()?.parse().ok()?;
            let name = std::fs::read_to_string(e.path().join("comm")).ok()?;
            name.starts_with(prefix).then_some(tid)
        })
        .collect()
}

impl Machine {
    /// Starts a machine. Events arrive on the returned receiver until it stops.
    pub fn start(entry: Entry, install: &Install) -> Result<(Arc<Self>, crossbeam_channel::Receiver<MachineEvent>), StartError> {
        let caps = host::HostCapabilities::detect();
        if let Some(b) = caps.blockers().into_iter().next() {
            return Err(StartError::Host(b));
        }
        let (qemu_bin, _) = caps.qemu.clone().expect("checked");
        let firmwares = firmware::list(&firmware::descriptor_dirs(Some(&qemu_bin)), caps.arch);
        let render_node = host::media::default_render_node();
        let usb = if entry.config.vr.passthrough { host::usb::list() } else { Vec::new() };
        // Start with what this host has; the saved configuration stays as it is.
        let adapted = adapt::adapt(&entry.config, &adapt::HostView { caps: &caps, firmwares: &firmwares, render_node: render_node.is_some(), usb: &usb });
        for n in &adapted.notices {
            log::info!("{}: {n}", entry.config.name);
        }
        let entry = Entry { config: adapted.config, ..entry };
        let c = &entry.config;

        // PCI devices must be on vfio-pci, with their group node open to this user.
        if !c.passthrough.pci.is_empty() {
            if !caps.iommu {
                return Err(StartError::Host(
                    "PCI passthrough needs the IOMMU: enable VT-d or AMD-Vi in the firmware and boot with intel_iommu=on or amd_iommu=on".into(),
                ));
            }
            let addrs: Vec<String> = c.passthrough.pci.iter().map(|p| p.address.clone()).collect();
            helper::ensure_vfio(&addrs).map_err(|e| StartError::Host(format!("cannot prepare PCI passthrough: {e}")))?;
        }

        let run = RunPaths::new(run_dir(c.id));
        if run.dir.exists() {
            // A previous run that did not clean up.
            let _ = std::fs::remove_dir_all(&run.dir);
        }
        std::fs::create_dir_all(&run.dir).map_err(io_err("runtime directory"))?;
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&run.dir, std::fs::Permissions::from_mode(0o700));

        let fw = firmware::choose(&firmwares, c.firmware.secure_boot);
        let launch = qemu::build(&LaunchInputs {
            config: c,
            arch: caps.arch,
            vm_dir: &entry.dir,
            run: &run,
            firmware: fw,
            render_node,
            tools_iso: install.tools_iso.clone(),
            passt: caps.passt.is_some() && caps.qemu_features.netdev_passt,
            sandbox: caps.qemu_features.sandbox,
            virtio_sound: caps.qemu_features.virtio_sound,
            direct_aio: caps.qemu_features.direct_aio(),
            audio_driver: caps.qemu_features.audio_driver(c.audio.backend),
        })?;
        if let Some((template, store)) = &launch.vars
            && !store.exists()
        {
            std::fs::copy(template, store).map_err(io_err("UEFI variable store"))?;
        }
        if c.firmware.tpm {
            std::fs::create_dir_all(entry.dir.join("tpm")).map_err(io_err("TPM state"))?;
        }

        // Sidecars first; QEMU connects to them.
        // Ended when the start fails; handed to the machine when it succeeds.
        let mut sidecars = Sidecars(Vec::new());
        for s in &launch.sidecars {
            let program = host::find_program(s.program).ok_or_else(|| StartError::Host(format!("{} is not installed", s.program)))?;
            let child = tied(Command::new(program).args(&s.args).stdin(Stdio::null())).spawn().map_err(io_err(s.name))?;
            sidecars.0.push(child);
            let child = sidecars.0.last_mut().expect("just pushed");
            wait_for_socket(&s.socket, child, Duration::from_secs(5))?;
        }

        // The CUBE device must be listening before QEMU starts.
        let mut cube_events = None;
        let cube = if c.cube.enabled {
            let mut offered = features::ALL;
            if !c.cube.clipboard {
                offered &= !features::CLIPBOARD;
            }
            if !c.cube.time_sync {
                offered &= !features::TIME_SYNC;
            }
            let (device, host, events) = cube_device::new(c.cube.shm_mib << 20, offered).map_err(io_err("CUBE device"))?;
            cube_device::serve(&run.cube, device).map_err(io_err("CUBE device socket"))?;
            cube_events = Some(events);
            Some(host)
        } else {
            None
        };

        let log = std::fs::File::create(&run.log).map_err(io_err("QEMU log"))?;
        log::info!("starting {}: {} {}", c.name, qemu_bin.display(), launch.args.join(" "));
        let mut child =
            tied(Command::new(&qemu_bin).args(&launch.args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log)).spawn().map_err(io_err("QEMU"))?;
        let ready = wait_for_socket(&run.qmp, &mut child, Duration::from_secs(15));
        let qmp = match ready
            .map_err(|e| crate::qmp::QmpError::Io(std::io::Error::other(e.to_string())))
            .and_then(|()| Qmp::connect(&run.qmp, Duration::from_secs(15)))
        {
            Ok(q) => q,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let log = std::fs::read_to_string(&run.log).unwrap_or_default();
                return Err(StartError::Host(format!("QEMU did not start: {e}\n{}", log.trim())));
            }
        };
        let (qmp, qmp_events) = qmp;

        if !c.cpu.pin.is_empty() {
            match qmp.vcpu_threads() {
                Ok(threads) => pin(&threads, &c.cpu.pin),
                Err(e) => log::warn!("cannot pin virtual CPUs: {e}"),
            }
        }
        if !c.cpu.emulator_pin.is_empty() {
            for prefix in ["IO ", "qemu-system", "worker"] {
                for tid in threads_named(child.id(), prefix) {
                    pin(&[tid], &c.cpu.emulator_pin[..1]);
                }
            }
        }

        let (events, events_rx) = crossbeam_channel::unbounded();
        let display_mode = c.display.mode;
        let passthrough_display = c.gpu.mode == GpuMode::Passthrough;
        let machine = Arc::new(Self {
            run,
            qemu: Mutex::new(Some(child)),
            sidecars: Mutex::new(std::mem::take(&mut sidecars.0)),
            qmp,
            cube,
            guest: Mutex::new(GuestStatus::default()),
            display: Mutex::new(None),
            rfb: Mutex::new(None),
            events,
            stopped: AtomicBool::new(false),
            quit_requested: AtomicBool::new(false),
            clipboard: Mutex::new(String::new()),
            entry,
        });

        if display_mode == DisplayMode::Integrated {
            match RfbClient::connect(&machine.run.vnc) {
                Ok(rfb) => {
                    *machine.display.lock() = Some(rfb.display.clone());
                    *machine.rfb.lock() = Some(rfb);
                }
                Err(e) => log::warn!("cannot connect to the display: {e}"),
            }
        }

        Self::spawn_watchers(&machine, qmp_events, cube_events, passthrough_display);
        for n in adapted.notices {
            let _ = machine.events.send(MachineEvent::Notice(n));
        }
        let _ = machine.events.send(MachineEvent::Running);
        Ok((machine, events_rx))
    }

    fn spawn_watchers(
        this: &Arc<Self>,
        qmp_events: crossbeam_channel::Receiver<QmpEvent>,
        cube_events: Option<crossbeam_channel::Receiver<CubeEvent>>,
        capture: bool,
    ) {
        // QEMU's exit.
        let m = this.clone();
        std::thread::spawn(move || {
            let status = loop {
                let mut guard = m.qemu.lock();
                let Some(child) = guard.as_mut() else { return };
                match child.try_wait() {
                    Ok(Some(status)) => break status,
                    Ok(None) => {}
                    Err(_) => return,
                }
                drop(guard);
                std::thread::sleep(Duration::from_millis(200));
            };
            let mut error = (!status.success()).then(|| {
                let log = std::fs::read_to_string(&m.run.log).unwrap_or_default();
                let tail: Vec<&str> = log.lines().rev().take(5).collect();
                format!("QEMU exited with {status}: {}", tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
            });
            if m.quit_requested.load(Ordering::SeqCst)
                && let Some(e) = error.take()
            {
                log::warn!("{}: after being turned off, {e}", m.entry.config.name);
            }
            m.cleanup();
            let _ = m.events.send(MachineEvent::Stopped { error });
        });

        // QEMU's events.
        let m = this.clone();
        std::thread::spawn(move || {
            for e in qmp_events {
                let ev = match e.name.as_str() {
                    "STOP" => Some(MachineEvent::Paused),
                    "RESUME" => Some(MachineEvent::Running),
                    _ => None,
                };
                if let Some(ev) = ev {
                    let _ = m.events.send(ev);
                }
            }
        });

        let (Some(cube), Some(cube_events)) = (this.cube.clone(), cube_events) else { return };

        // The device's state: greet a guest that comes up.
        let m = this.clone();
        let host = cube.clone();
        std::thread::spawn(move || {
            for e in cube_events {
                match e {
                    CubeEvent::GuestReady { features: f } => {
                        let send = |msg: Message<'_>| {
                            if let Err(e) = host.send(&msg, Duration::from_secs(1)) {
                                log::warn!("CUBE: {e}");
                            }
                        };
                        send(Message::Hello {
                            version: PROTOCOL_VERSION,
                            role: Role::Host,
                            features: f,
                            software: concat!("VirtualCUBE ", env!("CARGO_PKG_VERSION")),
                        });
                        if f & features::TIME_SYNC != 0 {
                            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as i64).unwrap_or(0);
                            send(Message::SetTime { unix_nanos: now });
                        }
                        send(Message::QueryInfo);
                        if capture && f & features::DISPLAY_CAPTURE != 0 {
                            send(Message::CaptureStart { max_fps: 120 });
                        }
                        for nic in &m.entry.config.network {
                            if let (Some(mac), true) = (vcube_core::config::parse_mac(&nic.mac), f & features::NET_TUNING != 0) {
                                let queues = if nic.queues == 0 { m.entry.config.cpu.vcpus.min(16) } else { nic.queues };
                                send(Message::NetTune { mac, queues });
                            }
                        }
                        let mut g = m.guest.lock();
                        g.connected = true;
                        g.features = f;
                        drop(g);
                        let _ = m.events.send(MachineEvent::GuestChanged);
                    }
                    CubeEvent::GuestReset => {
                        *m.guest.lock() = GuestStatus::default();
                        let _ = m.events.send(MachineEvent::GuestChanged);
                    }
                }
            }
        });

        // Messages from the guest.
        let m = this.clone();
        std::thread::Builder::new()
            .name("cube-host-rx".into())
            .spawn(move || {
                let mut buf = Vec::new();
                while !m.stopped.load(Ordering::SeqCst) {
                    let n = match cube.recv(&mut buf, Duration::from_millis(500)) {
                        Ok(Some(n)) => n,
                        Ok(None) => continue,
                        Err(e) => {
                            log::warn!("CUBE ring: {e}");
                            std::thread::sleep(Duration::from_millis(500));
                            continue;
                        }
                    };
                    match Message::decode(&buf[..n]) {
                        Ok(msg) => m.handle_guest_message(msg),
                        Err(cube_protocol::DecodeError::UnknownKind(_)) => {}
                        Err(e) => log::warn!("CUBE: bad message from the guest: {e}"),
                    }
                }
            })
            .ok();

        // The camera.
        if let (Some(path), Some(cube)) = (this.entry.config.camera.device.clone(), this.cube.clone()) {
            let m = this.clone();
            let cfg = this.entry.config.camera.clone();
            std::thread::spawn(move || m.camera_loop(&cube, &path, cfg.width.max(320), cfg.height.max(240), cfg.fps.max(5)));
        }
    }

    fn handle_guest_message(&self, msg: Message<'_>) {
        let mut changed = true;
        {
            let mut g = self.guest.lock();
            match msg {
                Message::Hello { software, features, .. } => {
                    log::info!("{}: guest agent {software} connected (features {features:#x})", self.entry.config.name);
                    g.software = software.to_owned();
                    g.features = features;
                }
                Message::Heartbeat { .. } => {
                    g.last_heartbeat = Some(Instant::now());
                    changed = false;
                }
                Message::GuestInfo { os, os_name, kernel, hostname, addresses } => {
                    log::info!("{}: guest {os_name} ({kernel}), host name {hostname}, addresses {addresses}", self.entry.config.name);
                    g.os = Some(os);
                    g.os_name = os_name.to_owned();
                    g.kernel = kernel.to_owned();
                    g.hostname = hostname.to_owned();
                    g.addresses = addresses.to_owned();
                }
                Message::GpuInfo { apis, renderer, driver } => {
                    g.gpu_apis = apis;
                    g.gpu_renderer = renderer.to_owned();
                    g.gpu_driver = driver.to_owned();
                }
                Message::Session { logged_in, locked } => {
                    g.logged_in = logged_in;
                    g.locked = locked;
                }
                _ => changed = false,
            }
        }
        match msg {
            Message::ClipboardText { text } => {
                let mut last = self.clipboard.lock();
                if *last != text {
                    *last = text.to_owned();
                    let _ = self.events.send(MachineEvent::Clipboard(text.to_owned()));
                }
            }
            Message::FrameReady { slot, width, height, stride, .. } => {
                if let Some(cube) = &self.cube {
                    let size = stride as usize * height as usize;
                    if width > 0 && height > 0 && size <= cube.layout().slot_size as usize && stride >= width * 4 {
                        let mut frame = vec![0u8; size];
                        if cube.read_slot(slot, 0, &mut frame) {
                            let mut d = self.display.lock();
                            let display = d.get_or_insert_with(|| Display::new(width, height)).clone();
                            drop(d);
                            display.replace(width, height, stride as usize, &frame);
                        }
                    }
                    let _ = cube.send(&Message::SurfaceRelease { slot }, Duration::from_millis(50));
                }
            }
            Message::Log { level, text } => {
                log::log!(target: "guest", match level { 0 | 1 => log::Level::Error, 2 => log::Level::Warn, 3 => log::Level::Info, _ => log::Level::Debug }, "{text}")
            }
            Message::Error { code, text } => log::warn!("guest agent error {code}: {text}"),
            _ => {}
        }
        if changed {
            let _ = self.events.send(MachineEvent::GuestChanged);
        }
    }

    fn camera_loop(&self, cube: &CubeHost, path: &Path, width: u32, height: u32, fps: u32) {
        let Some(slot) = cube.layout().camera_slot() else {
            log::warn!("the CUBE shared memory is too small for a camera: give it 32 MiB or more");
            return;
        };
        // Wait for an agent that can show a camera.
        while !self.stopped.load(Ordering::SeqCst) && (!cube.guest_ready() || cube.features() & features::CAMERA == 0) {
            std::thread::sleep(Duration::from_millis(500));
        }
        let mut cam = match camera::Camera::open(path, width, height, fps) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("camera {}: {e}", path.display());
                return;
            }
        };
        let start = Message::CameraStart { width: cam.width, height: cam.height, fourcc: cam.fourcc, fps };
        if cube.send(&start, Duration::from_secs(1)).is_err() {
            return;
        }
        let mut seq = 0u64;
        // The single camera slot is free again when the guest releases it; until then
        // frames are dropped, so the guest always gets the newest.
        let mut last_sent = Instant::now() - Duration::from_secs(1);
        while !self.stopped.load(Ordering::SeqCst) && cube.guest_ready() {
            let result = cam.next_frame(Duration::from_millis(500), |data| {
                if last_sent.elapsed() < Duration::from_millis(1000 / fps as u64 / 2) {
                    return None;
                }
                cube.write_slot(slot, data).then_some(data.len())
            });
            match result {
                Ok(Some(Some(len))) => {
                    seq += 1;
                    last_sent = Instant::now();
                    let _ = cube.send(&Message::CameraFrame { slot, len: len as u32, seq }, Duration::from_millis(20));
                }
                Ok(_) => {}
                Err(e) => {
                    log::warn!("camera: {e}");
                    break;
                }
            }
        }
        let _ = cube.send(&Message::CameraStop, Duration::from_millis(100));
    }

    fn cleanup(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(rfb) = self.rfb.lock().take() {
            rfb.close();
        }
        for mut s in self.sidecars.lock().drain(..) {
            let _ = s.kill();
            let _ = s.wait();
        }
        let _ = std::fs::remove_dir_all(&self.run.dir);
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Asks the guest to shut down: through the agent when it runs, else with ACPI.
    pub fn shutdown(&self) -> Result<(), crate::qmp::QmpError> {
        if let Some(cube) = &self.cube
            && cube.features() & features::POWER != 0
            && cube.send(&Message::Power { action: PowerAction::Shutdown }, Duration::from_millis(500)).is_ok()
        {
            return Ok(());
        }
        self.qmp.execute("system_powerdown", serde_json::Value::Null).map(|_| ())
    }

    /// Turns the machine off at once.
    pub fn force_off(&self) {
        self.quit_requested.store(true, Ordering::SeqCst);
        if self.qmp.execute("quit", serde_json::Value::Null).is_err()
            && let Some(child) = self.qemu.lock().as_mut()
        {
            let _ = child.kill();
        }
    }

    pub fn reset(&self) -> Result<(), crate::qmp::QmpError> {
        self.qmp.execute("system_reset", serde_json::Value::Null).map(|_| ())
    }

    pub fn pause(&self) -> Result<(), crate::qmp::QmpError> {
        self.qmp.execute("stop", serde_json::Value::Null).map(|_| ())
    }

    pub fn resume(&self) -> Result<(), crate::qmp::QmpError> {
        self.qmp.execute("cont", serde_json::Value::Null).map(|_| ())
    }

    /// Plugs a host USB device into the running machine.
    pub fn attach_usb(&self, id: &str, vendor: u16, product: u16) -> Result<(), crate::qmp::QmpError> {
        self.qmp.execute("device_add", json!({"driver": "usb-host", "id": id, "bus": "xhci.0", "vendorid": vendor, "productid": product})).map(|_| ())
    }

    pub fn detach_usb(&self, id: &str) -> Result<(), crate::qmp::QmpError> {
        self.qmp.execute("device_del", json!({"id": id})).map(|_| ())
    }

    /// Gives the guest the host's clipboard text.
    pub fn set_clipboard(&self, text: &str) {
        let mut last = self.clipboard.lock();
        if *last == text {
            return;
        }
        *last = text.to_owned();
        drop(last);
        if let Some(cube) = &self.cube
            && cube.features() & features::CLIPBOARD != 0
        {
            let _ = cube.send(&Message::ClipboardText { text }, Duration::from_millis(100));
        }
    }

    /// The window's size changed: resize the guest's display to fit.
    /// Asks the guest for a screen of this size. Returns whether the guest agent took the
    /// request; when it did not (it has not connected yet), ask again later.
    pub fn resize_display(&self, width: u32, height: u32, scale_permille: u32) -> bool {
        if !self.entry.config.cube.auto_resize {
            return true;
        }
        if let Some(rfb) = self.rfb.lock().as_ref() {
            let _ = rfb.resize(width, height);
        }
        match &self.cube {
            Some(cube) if cube.features() & features::DISPLAY_RESIZE != 0 => {
                cube.send(&Message::DisplayResize { width, height, scale_permille }, Duration::from_millis(50)).is_ok()
            }
            _ => false,
        }
    }

    /// Input for a guest whose screen the agent captures (no QEMU display): it goes through
    /// the CUBE device to the agent, which injects it.
    pub fn agent_input(&self, msg: &Message<'_>) -> bool {
        match &self.cube {
            Some(cube) if cube.features() & features::INPUT_INJECT != 0 => cube.send(msg, Duration::from_millis(20)).is_ok(),
            _ => false,
        }
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.cleanup();
    }
}

/// Programs started beside QEMU, ended when dropped.
struct Sidecars(Vec<Child>);

impl Drop for Sidecars {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Makes `cmd`'s process get SIGTERM when the thread that starts it ends, which for the app
/// is when the app does: the CUBE device lives in this process, so a QEMU left behind would
/// run a machine nobody can reach. (Start machines from a long-lived thread, such as the
/// app's executor threads.)
fn tied(cmd: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    let parent = std::process::id() as libc::pid_t;
    // SAFETY: the closure runs between fork and exec and only makes async-signal-safe calls.
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM as libc::c_ulong) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // The parent may have ended before prctl.
            if libc::getppid() != parent {
                libc::_exit(1);
            }
            Ok(())
        })
    }
}

/// Creates a disk image with `qemu-img`: qcow2 with lazy refcounts and preallocated
/// metadata, which grows without the cost of allocating metadata at write time.
pub fn create_disk(path: &Path, size_gib: u64, format: vcube_core::config::DiskFormat) -> std::io::Result<()> {
    let program = host::find_program("qemu-img").ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "qemu-img is not installed"))?;
    let qcow2 = format == vcube_core::config::DiskFormat::Qcow2;
    // zstd compression needs QEMU 5.1 built with zstd; without either, the image is made
    // with the default compression instead of not at all.
    let options: &[Option<&str>] = if qcow2 {
        &[
            Some("cluster_size=64k,lazy_refcounts=on,preallocation=metadata,compression_type=zstd"),
            Some("cluster_size=64k,lazy_refcounts=on,preallocation=metadata"),
        ]
    } else {
        &[None]
    };
    let mut last = String::new();
    for o in options {
        let mut cmd = Command::new(&program);
        cmd.arg("create").arg("-q").arg("-f").arg(format.as_str());
        if let Some(o) = o {
            cmd.arg("-o").arg(o);
        }
        let out = cmd.arg(path).arg(format!("{size_gib}G")).output()?;
        if out.status.success() {
            return Ok(());
        }
        last = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let _ = std::fs::remove_file(path);
    }
    Err(std::io::Error::other(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_dirs_fit_sockets() {
        let id = uuid::Uuid::new_v4();
        let dir = run_dir(id);
        assert!(dir.join("cube.sock").as_os_str().len() <= 107, "{}", dir.display());
        let short = short_run_dir(id).unwrap();
        assert!(short.as_os_str().len() <= MAX_SOCKET_DIR);
    }
}
