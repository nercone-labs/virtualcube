//! A running virtual machine: QEMU and its sidecars, the CUBE device and the guest agent,
//! the display, and the controls.
//!
//! Threads, each ending with the machine:
//! - QEMU's reaper ([`Process`]) and a watcher that cleans up when it ends;
//! - QMP's reader, whose events update the run state;
//! - the display client, which reconnects while QEMU runs;
//! - with the CUBE device: its vfio-user server, the guest agent's messages, and the camera.
//!
//! Everything that changes bumps [`Machine::signal`], which the interface awaits.

use crate::cube_device::{self, CubeEvent, CubeHost};
use crate::display::{Display, Order, Source};
use crate::process::Process;
use crate::qmp::{Qmp, QmpEvent};
use crate::rfb::RfbClient;
use crate::signal::Signal;
use crate::{camera, helper};
use cube_protocol::message::{OsFamily, PixelFormat, PowerAction, Role};
use cube_protocol::{Message, PROTOCOL_VERSION, features};
use parking_lot::Mutex;
use serde_json::json;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use vcube_core::adapt;
use vcube_core::config::{DisplayMode, GpuMode};
use vcube_core::host::{self, firmware};
use vcube_core::qemu::{self, LaunchInputs, RunPaths};
use vcube_core::store::Entry;

/// Something that happened to a machine, for the interface.
#[derive(Clone, Debug, PartialEq)]
pub enum MachineEvent {
    Running,
    Paused,
    /// QEMU exited; the text says why when it failed.
    Stopped {
        error: Option<String>,
    },
    /// The guest agent connected, left, or sent news about the guest.
    GuestChanged,
    /// The guest's clipboard changed.
    Clipboard(String),
    /// Something the user should know: a part of the configuration this host cannot give
    /// the machine, which it started without; a guest that crashed.
    Notice(String),
}

/// Whether the guest runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RunState {
    Running = 0,
    Paused = 1,
    /// Shutting down at the user's request.
    Stopping = 2,
    Stopped = 3,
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

/// What QEMU uses of the host, for the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    /// CPU time over the last sample, as a share of one host CPU (1.0 = one CPU busy).
    pub cpu: f32,
    /// Resident memory, in bytes.
    pub memory: u64,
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
    #[error("this machine is already running in another VirtualCUBE")]
    AlreadyRunning,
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
    /// What the machine started without, one sentence each.
    pub notices: Vec<String>,
    qemu: Process,
    sidecars: Mutex<Vec<Process>>,
    pub qmp: Qmp,
    pub cube: Option<CubeHost>,
    cube_server: Mutex<Option<cube_device::Server>>,
    pub guest: Mutex<GuestStatus>,
    /// The screen, when the machine shows it in VirtualCUBE.
    pub display: Option<Arc<Display>>,
    rfb: Mutex<Option<Arc<RfbClient>>>,
    events: crossbeam_channel::Sender<MachineEvent>,
    signal: Arc<Signal>,
    state: AtomicU8,
    stopped: AtomicBool,
    /// VirtualCUBE asked QEMU to quit (or killed it): how it exits then is logged, not shown
    /// to the user, whose machine was turned off as asked.
    quit_requested: AtomicBool,
    /// The clipboard text last exchanged, so a change is not echoed back.
    clipboard: Mutex<String>,
    /// USB devices plugged in while running, by their QEMU IDs.
    hotplugged: Mutex<Vec<String>>,
    /// USB devices of the configuration chosen by vendor and product, which QEMU started
    /// with (as `usb0`, `usb1`...): their IDs, while they are plugged in.
    started_usb: Mutex<Vec<((u16, u16), String)>>,
    /// The guest has released the camera's surface slot: the next frame may be written.
    camera_slot_free: AtomicBool,
    usage: Mutex<(Instant, u64, Usage)>,
    started: Instant,
    /// Held while the machine runs: an exclusive lock on its directory.
    _lock: File,
}

/// The longest path the runtime directory may have: a Unix socket's path has at most 107
/// bytes, and the sockets in it have names up to [`qemu::LONGEST_SOCKET_NAME`].
const MAX_SOCKET_DIR: usize = 107 - 1 - qemu::LONGEST_SOCKET_NAME.len();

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

/// Locks a machine's directory, so two VirtualCUBEs never run the same machine (they would
/// share its disks and runtime directory). The lock goes with the process.
fn lock_dir(dir: &Path) -> Result<File, StartError> {
    use std::os::fd::AsRawFd;
    let path = dir.join(".lock");
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(io_err("machine lock"))?;
    // SAFETY: a plain system call on a descriptor this process owns.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let e = std::io::Error::last_os_error();
        return Err(if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
            StartError::AlreadyRunning
        } else {
            StartError::Io { what: "machine lock".into(), source: e }
        });
    }
    Ok(file)
}

/// Whether another process holds a machine's lock: it runs elsewhere.
pub fn running_elsewhere(dir: &Path) -> bool {
    use std::os::fd::AsRawFd;
    let Ok(file) = File::open(dir.join(".lock")) else { return false };
    // SAFETY: plain system calls on a descriptor this process owns.
    unsafe {
        if libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) != 0 {
            return true;
        }
        libc::flock(file.as_raw_fd(), libc::LOCK_UN);
    }
    false
}

/// Waits until `ready` holds, while `process` (called `name` in errors) runs.
fn wait_until(name: &str, process: &Process, timeout: Duration, ready: impl Fn() -> bool) -> Result<(), StartError> {
    let deadline = Instant::now() + timeout;
    while !ready() {
        if let Some(status) = process.exit_status() {
            return Err(StartError::Host(format!("{name} exited with {status} before it was ready")));
        }
        if Instant::now() > deadline {
            return Err(StartError::Host(format!("{name} was not ready after {} seconds", timeout.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Whether a Unix socket of this network namespace listens at `path`. Unlike its file's
/// existence (the file appears at bind, before listen), this asks nothing of the listener:
/// a test connection would be the one client of a `--one-off` passt.
fn listening(path: &Path) -> bool {
    match std::fs::read_to_string("/proc/net/unix") {
        Ok(table) => listening_in(&table, &path.to_string_lossy()),
        Err(_) => path.exists(),
    }
}

/// Whether the /proc/net/unix `table` has a listening socket bound to `path`.
fn listening_in(table: &str, path: &str) -> bool {
    /// `__SO_ACCEPTCON` in the flags: the socket listens.
    const ACCEPTING: u32 = 1 << 16;
    table.lines().skip(1).any(|line| {
        // Num RefCount Protocol Flags Type St Inode Path: the columns are padded with spaces,
        // and the path, which may contain spaces, is the rest of the line.
        let mut rest = line;
        let mut fields = [""; 7];
        for field in &mut fields {
            rest = rest.trim_start();
            let end = rest.find(' ').unwrap_or(rest.len());
            (*field, rest) = rest.split_at(end);
        }
        rest.strip_prefix(' ') == Some(path) && u32::from_str_radix(fields[3], 16).is_ok_and(|f| f & ACCEPTING != 0)
    })
}

/// Pins each thread of `threads` to the host CPU of the same index in `cpus`.
fn pin_each(threads: &[i32], cpus: &[u32]) {
    for (&tid, &cpu) in threads.iter().zip(cpus) {
        pin(tid, &[cpu]);
    }
}

/// Lets thread `tid` run on `cpus` only.
fn pin(tid: i32, cpus: &[u32]) {
    // SAFETY: a cpu_set_t on the stack, filled by the libc macros.
    let ok = unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        for &cpu in cpus {
            if (cpu as usize) < libc::CPU_SETSIZE as usize {
                libc::CPU_SET(cpu as usize, &mut set);
            }
        }
        libc::sched_setaffinity(tid, std::mem::size_of::<libc::cpu_set_t>(), &set) == 0
    };
    if !ok {
        log::warn!("cannot pin thread {tid} to CPUs {cpus:?}: {}", std::io::Error::last_os_error());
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

/// The CPU time (in clock ticks) and resident memory (in bytes) of a process.
fn proc_usage(pid: u32) -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name is in parentheses and may contain spaces.
    let rest = &stat[stat.rfind(')')? + 2..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // utime and stime are fields 14 and 15 of stat(5); `rest` starts at field 3.
    let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    let statm = std::fs::read_to_string(format!("/proc/{pid}/statm")).ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: sysconf cannot fail for these names.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
    Some((ticks, pages * page))
}

/// The tail of QEMU's log, for an error message.
fn log_tail(path: &Path, lines: usize) -> String {
    let log = std::fs::read_to_string(path).unwrap_or_default();
    let tail: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).rev().take(lines).collect();
    tail.into_iter().rev().collect::<Vec<_>>().join("\n")
}

/// `path` with `.suffix` added to its name: `uefi-vars.qcow2.old`.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    PathBuf::from(name)
}

/// Ends the children of a start that failed.
struct Cleanup {
    processes: Vec<Process>,
    server: Option<cube_device::Server>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(mut s) = self.server.take() {
            s.stop();
        }
        for p in self.processes.drain(..).rev() {
            p.terminate(Duration::from_secs(2));
        }
    }
}

impl Machine {
    /// Starts a machine. Events arrive on the returned receiver until it stops; each also
    /// bumps [`Machine::signal`].
    pub fn start(entry: Entry, install: &Install) -> Result<(Arc<Self>, crossbeam_channel::Receiver<MachineEvent>), StartError> {
        let lock = lock_dir(&entry.dir)?;
        let caps = host::HostCapabilities::detect();
        if let Some(b) = caps.blockers().into_iter().next() {
            return Err(StartError::Host(b));
        }
        let (qemu_bin, _) = caps.qemu.clone().expect("checked");
        let firmwares = firmware::list(&firmware::descriptor_dirs(Some(&qemu_bin)), caps.arch);
        let render_node = host::media::default_render_node();
        let usb = if entry.config.vr.passthrough { host::usb::list() } else { Vec::new() };
        // Start with what this host has; the saved configuration stays as it is.
        let mut adapted = adapt::adapt(&entry.config, &adapt::HostView { caps: &caps, firmwares: &firmwares, render_node: render_node.is_some(), usb: &usb });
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
        // A previous run that did not clean up; the lock says no other process uses it.
        let _ = std::fs::remove_dir_all(&run.dir);
        {
            use std::os::unix::fs::DirBuilderExt;
            if let Some(parent) = run.dir.parent() {
                let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(parent);
            }
            std::fs::DirBuilder::new().mode(0o700).create(&run.dir).map_err(io_err("runtime directory"))?;
        }

        let fw = firmware::choose(&firmwares, c.firmware.secure_boot);
        let launch = qemu::build(&LaunchInputs {
            config: c,
            arch: caps.arch,
            vm_dir: &entry.dir,
            run: &run,
            firmware: fw,
            render_node,
            tools_iso: install.tools_iso.clone(),
            passt: caps.passt_networking(),
            sandbox: caps.qemu_features.sandbox,
            vhost_net: caps.vhost_net,
            virtio_sound: caps.qemu_features.virtio_sound,
            direct_aio: caps.qemu_features.direct_aio(),
            audio_driver: caps.qemu_features.audio_driver(c.audio.backend),
        })?;
        if let Some((template, store)) = &launch.vars {
            use std::os::unix::ffi::OsStrExt;
            // The template a store was copied from is recorded beside it: a store of another
            // template (Secure Boot turned on or off) lacks the keys this firmware expects,
            // so it is put aside and made afresh.
            let record = beside(store, "source");
            if store.exists()
                && let Ok(source) = std::fs::read(&record)
                && source != template.as_os_str().as_bytes()
            {
                let old = beside(store, "old");
                std::fs::rename(store, &old).map_err(io_err("UEFI variable store"))?;
                adapted.notices.push(format!(
                    "The UEFI variables were reset: the machine now boots with different firmware (Secure Boot changed). The old ones are in {}.",
                    old.display()
                ));
            }
            if !store.exists() {
                // Copied beside and renamed, so a failed copy never leaves a short store behind.
                let tmp = store.with_extension("tmp");
                std::fs::copy(template, &tmp).map_err(io_err("UEFI variable store"))?;
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
                std::fs::rename(&tmp, store).map_err(io_err("UEFI variable store"))?;
                if let Err(e) = std::fs::write(&record, template.as_os_str().as_bytes()) {
                    log::warn!("{}: {e}", record.display());
                }
            }
        }
        if c.firmware.tpm {
            use std::os::unix::fs::DirBuilderExt;
            let dir = entry.dir.join("tpm");
            if !dir.is_dir() {
                std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(io_err("TPM state"))?;
            }
        }

        // Sidecars first; QEMU connects to them. Ended when the start fails.
        let mut cleanup = Cleanup { processes: Vec::new(), server: None };
        for s in &launch.sidecars {
            let program = host::find_program(s.program).ok_or_else(|| StartError::Host(format!("{} is not installed", s.program)))?;
            let log = File::create(s.log()).map_err(io_err(format!("{} log", s.name)))?;
            let mut cmd = Command::new(program);
            cmd.args(&s.args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
            let p = Process::spawn(cmd, s.name).map_err(io_err(s.name))?;
            let ready = wait_until(s.name, &p, Duration::from_secs(10), || listening(&s.socket));
            cleanup.processes.push(p);
            if let Err(e) = ready {
                return Err(StartError::Host(format!("{e}\n{}", log_tail(&s.log(), 10)).trim_end().to_owned()));
            }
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
            cleanup.server = Some(cube_device::serve(&run.cube, device).map_err(io_err("CUBE device socket"))?);
            cube_events = Some(events);
            Some(host)
        } else {
            None
        };

        let log = File::create(&run.log).map_err(io_err("QEMU log"))?;
        log::info!("starting {}: {} {}", c.name, qemu_bin.display(), launch.args.join(" "));
        let mut cmd = Command::new(&qemu_bin);
        cmd.args(&launch.args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
        let qemu = Process::spawn(cmd, "qemu").map_err(io_err("QEMU"))?;
        let qmp = wait_until("QEMU", &qemu, Duration::from_secs(30), || listening(&run.qmp))
            .map_err(|e| crate::qmp::QmpError::Io(std::io::Error::other(e.to_string())))
            .and_then(|()| Qmp::connect(&run.qmp, Duration::from_secs(15)));
        let (qmp, qmp_events) = match qmp {
            Ok(q) => q,
            Err(e) => {
                qemu.terminate(Duration::from_secs(2));
                return Err(StartError::Host(format!("QEMU did not start: {e}\n{}", log_tail(&run.log, 20))));
            }
        };

        if !c.cpu.pin.is_empty() {
            match qmp.vcpu_threads() {
                Ok(threads) => pin_each(&threads, &c.cpu.pin),
                Err(e) => log::warn!("cannot pin virtual CPUs: {e}"),
            }
        }
        if !c.cpu.emulator_pin.is_empty() {
            for prefix in ["IO ", "qemu-system", "worker", "vhost"] {
                for tid in threads_named(qemu.pid(), prefix) {
                    pin(tid, &c.cpu.emulator_pin);
                }
            }
        }

        let (events, events_rx) = crossbeam_channel::unbounded();
        let display = (c.display.mode == DisplayMode::Integrated).then(Display::new);
        let capture = c.gpu.mode == GpuMode::Passthrough;
        let server = cleanup.server.take();
        let sidecars = std::mem::take(&mut cleanup.processes);
        // Named as qemu::build names them.
        let started_usb =
            c.passthrough.usb.iter().enumerate().filter_map(|(i, u)| Some((vcube_core::config::parse_usb_id(u.id.as_deref()?)?, format!("usb{i}")))).collect();
        let machine = Arc::new(Self {
            run,
            notices: adapted.notices.clone(),
            qemu,
            sidecars: Mutex::new(sidecars),
            qmp,
            cube,
            cube_server: Mutex::new(server),
            guest: Mutex::new(GuestStatus::default()),
            display,
            rfb: Mutex::new(None),
            events,
            signal: Signal::new(),
            state: AtomicU8::new(RunState::Running as u8),
            stopped: AtomicBool::new(false),
            quit_requested: AtomicBool::new(false),
            clipboard: Mutex::new(String::new()),
            hotplugged: Mutex::new(Vec::new()),
            started_usb: Mutex::new(started_usb),
            camera_slot_free: AtomicBool::new(true),
            usage: Mutex::new((Instant::now(), 0, Usage::default())),
            started: Instant::now(),
            _lock: lock,
            entry,
        });

        Self::spawn_threads(&machine, qmp_events, cube_events, capture);
        for n in adapted.notices {
            machine.emit(MachineEvent::Notice(n));
        }
        machine.emit(MachineEvent::Running);
        Ok((machine, events_rx))
    }

    fn emit(&self, event: MachineEvent) {
        let _ = self.events.send(event);
        self.signal.notify();
    }

    /// Bumped whenever an event is sent or the guest's status changes; closed when the
    /// machine has stopped.
    pub fn signal(&self) -> &Arc<Signal> {
        &self.signal
    }

    pub fn state(&self) -> RunState {
        match self.state.load(Ordering::Acquire) {
            0 => RunState::Running,
            1 => RunState::Paused,
            2 => RunState::Stopping,
            _ => RunState::Stopped,
        }
    }

    fn set_state(&self, state: RunState) {
        self.state.store(state as u8, Ordering::Release);
    }

    pub fn started(&self) -> Instant {
        self.started
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// How QEMU ended, once it has.
    pub fn qemu_exit_status(&self) -> Option<std::process::ExitStatus> {
        self.qemu.exit_status()
    }

    fn spawn_threads(
        this: &Arc<Self>,
        qmp_events: crossbeam_channel::Receiver<QmpEvent>,
        cube_events: Option<crossbeam_channel::Receiver<CubeEvent>>,
        capture: bool,
    ) {
        // QEMU's end.
        let m = this.clone();
        let _ = std::thread::Builder::new().name("qemu-watch".into()).spawn(move || {
            let status = m.qemu.wait(None).expect("waits forever");
            let mut error = (!status.success()).then(|| format!("QEMU exited with {status}: {}", log_tail(&m.run.log, 5)));
            if m.quit_requested.load(Ordering::SeqCst)
                && let Some(e) = error.take()
            {
                log::warn!("{}: after being turned off, {e}", m.entry.config.name);
            }
            m.cleanup();
            m.emit(MachineEvent::Stopped { error });
            m.signal.close();
        });

        // QEMU's events.
        let m = this.clone();
        let _ = std::thread::Builder::new().name("qmp-events".into()).spawn(move || {
            for e in qmp_events {
                match e.name.as_str() {
                    "STOP" if m.state() != RunState::Stopping => {
                        m.set_state(RunState::Paused);
                        m.emit(MachineEvent::Paused);
                    }
                    "RESUME" => {
                        m.set_state(RunState::Running);
                        m.emit(MachineEvent::Running);
                    }
                    "GUEST_PANICKED" => m.emit(MachineEvent::Notice(format!("{}: the guest's system crashed.", m.entry.config.name))),
                    "DEVICE_DELETED" => {
                        if let Some(id) = e.data.get("device").and_then(|d| d.as_str()) {
                            m.hotplugged.lock().retain(|d| d != id);
                            m.started_usb.lock().retain(|(_, d)| d != id);
                            m.signal.notify();
                        }
                    }
                    _ => {}
                }
            }
        });

        if this.display.is_some() {
            let m = this.clone();
            let _ = std::thread::Builder::new().name("rfb-connect".into()).spawn(move || m.display_loop());
        }

        let (Some(cube), Some(cube_events)) = (this.cube.clone(), cube_events) else { return };

        // The device's state: greet a guest that comes up.
        let m = this.clone();
        let host = cube.clone();
        let _ = std::thread::Builder::new().name("cube-events".into()).spawn(move || {
            // The device, and with it the sending end, lives as long as the machine, which
            // this thread holds: it ends when the machine stops, not when the channel closes.
            while !m.is_stopped() {
                let Ok(e) = cube_events.recv_timeout(Duration::from_millis(500)) else { continue };
                match e {
                    CubeEvent::GuestReady { features: f } => m.greet(&host, f, capture),
                    CubeEvent::GuestReset => {
                        *m.guest.lock() = GuestStatus::default();
                        m.camera_slot_free.store(true, Ordering::SeqCst);
                        m.leave_capture();
                        m.emit(MachineEvent::GuestChanged);
                    }
                }
            }
        });

        // Messages from the guest.
        let m = this.clone();
        let _ = std::thread::Builder::new().name("cube-host-rx".into()).spawn(move || {
            let mut buf = Vec::new();
            let mut errors = 0u32;
            while !m.stopped.load(Ordering::SeqCst) {
                let n = match cube.recv(&mut buf, Duration::from_millis(500)) {
                    Ok(Some(n)) => n,
                    Ok(None) => continue,
                    Err(e) => {
                        // A corrupt ring stays corrupt until the guest resets the device: say
                        // so once, then wait for the reset quietly.
                        if errors == 0 {
                            log::warn!("{}: CUBE ring: {e}", m.entry.config.name);
                        }
                        errors = errors.saturating_add(1);
                        std::thread::sleep(Duration::from_millis(500));
                        continue;
                    }
                };
                errors = 0;
                match Message::decode(&buf[..n]) {
                    Ok(msg) => m.handle_guest_message(msg),
                    Err(cube_protocol::DecodeError::UnknownKind(_)) => {}
                    Err(e) => log::warn!("{}: bad message from the guest: {e}", m.entry.config.name),
                }
            }
        });

        // The camera.
        if let Some(path) = this.entry.config.camera.device.clone() {
            let m = this.clone();
            let cfg = this.entry.config.camera.clone();
            let cube = this.cube.clone().expect("checked");
            let _ = std::thread::Builder::new()
                .name("camera".into())
                .spawn(move || m.camera_loop(&cube, &path, cfg.width.max(320), cfg.height.max(240), cfg.fps.clamp(5, 120)));
        }
    }

    /// Connects to QEMU's display, and again whenever the connection drops while QEMU runs.
    fn display_loop(self: Arc<Self>) {
        let Some(display) = self.display.clone() else { return };
        let mut backoff = Duration::from_millis(50);
        while !self.is_stopped() {
            let (ended_tx, ended) = crossbeam_channel::bounded::<()>(1);
            match RfbClient::connect(&self.run.vnc, display.clone(), move |e| {
                log::debug!("display connection ended: {e}");
                let _ = ended_tx.send(());
            }) {
                Ok(client) => {
                    backoff = Duration::from_millis(50);
                    *self.rfb.lock() = Some(client.clone());
                    display.set_qemu_connected(true);
                    while !self.is_stopped() && ended.recv_timeout(Duration::from_millis(500)).is_err() {}
                    client.close();
                    *self.rfb.lock() = None;
                    display.set_qemu_connected(false);
                }
                Err(e) => {
                    log::debug!("cannot connect to the display yet: {e}");
                    std::thread::sleep(backoff);
                    backoff = (backoff * 2).min(Duration::from_secs(2));
                }
            }
        }
    }

    fn greet(&self, host: &CubeHost, f: u64, capture: bool) {
        let send = |msg: Message<'_>| {
            if let Err(e) = host.send(&msg, Duration::from_secs(1)) {
                log::warn!("{}: CUBE: {e}", self.entry.config.name);
            }
        };
        send(Message::Hello { version: PROTOCOL_VERSION, role: Role::Host, features: f, software: concat!("VirtualCUBE ", env!("CARGO_PKG_VERSION")) });
        if f & features::TIME_SYNC != 0 {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as i64).unwrap_or(0);
            send(Message::SetTime { unix_nanos: now });
        }
        send(Message::QueryInfo);
        if capture && self.display.is_some() && f & features::DISPLAY_CAPTURE != 0 {
            send(Message::CaptureStart { max_fps: 120 });
        }
        if f & features::NET_TUNING != 0 {
            for nic in &self.entry.config.network {
                if let Some(mac) = vcube_core::config::parse_mac(&nic.mac) {
                    let queues = if nic.queues == 0 { self.entry.config.cpu.vcpus.min(16) } else { nic.queues };
                    send(Message::NetTune { mac, queues });
                }
            }
        }
        // What the host's clipboard holds now.
        let text = self.clipboard.lock().clone();
        if f & features::CLIPBOARD != 0 && !text.is_empty() {
            let _ = host.send(&Message::ClipboardText { text: &text }, Duration::from_millis(200));
        }
        let mut g = self.guest.lock();
        g.connected = true;
        g.features = f;
        drop(g);
        self.emit(MachineEvent::GuestChanged);
    }

    /// The display connection, taken out of its lock: its calls may block (briefly), and
    /// the lock is not held meanwhile.
    fn rfb(&self) -> Option<Arc<RfbClient>> {
        self.rfb.lock().clone()
    }

    /// The agent's capture stopped: show QEMU's display again.
    fn leave_capture(&self) {
        if let Some(d) = &self.display
            && d.set_source(Source::Qemu)
            && let Some(rfb) = self.rfb()
        {
            let _ = rfb.refresh();
        }
    }

    fn handle_guest_message(&self, msg: Message<'_>) {
        let name = &self.entry.config.name;
        let mut changed = true;
        {
            let mut g = self.guest.lock();
            match msg {
                Message::Hello { software, features, .. } => {
                    log::info!("{name}: guest agent {software} connected (features {features:#x})");
                    g.software = software.chars().take(128).collect();
                    g.features &= features;
                }
                Message::Heartbeat { .. } => {
                    g.last_heartbeat = Some(Instant::now());
                    changed = false;
                }
                Message::GuestInfo { os, os_name, kernel, hostname, addresses } => {
                    log::info!("{name}: guest {os_name} ({kernel}), host name {hostname}, addresses {addresses}");
                    g.os = Some(os);
                    g.os_name = os_name.chars().take(256).collect();
                    g.kernel = kernel.chars().take(256).collect();
                    g.hostname = hostname.chars().take(256).collect();
                    g.addresses = addresses.chars().take(4096).collect();
                }
                Message::GpuInfo { apis, renderer, driver } => {
                    g.gpu_apis = apis;
                    g.gpu_renderer = renderer.chars().take(256).collect();
                    g.gpu_driver = driver.chars().take(256).collect();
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
                    drop(last);
                    self.emit(MachineEvent::Clipboard(text.to_owned()));
                }
            }
            Message::FrameReady { slot, width, height, stride, format, damage, .. } => {
                if let (Some(cube), Some(display)) = (&self.cube, &self.display) {
                    let order = match format {
                        PixelFormat::Bgra8 => Order::Bgrx,
                        PixelFormat::Rgba8 => Order::Rgbx,
                    };
                    let len = (stride as usize).saturating_mul(height as usize);
                    let damage = [(damage[0], damage[1], damage[2], damage[3])];
                    let shown = cube.with_slot(slot, len, |bytes| {
                        display.set_source(Source::Agent);
                        display.publish(Source::Agent, width, height, stride as usize, order, bytes, if damage[0].2 == 0 { &[] } else { &damage })
                    });
                    if shown != Some(true) {
                        log::debug!("{name}: dropped a captured frame ({width}x{height}, stride {stride}, slot {slot})");
                    }
                    let _ = cube.send(&Message::SurfaceRelease { slot }, Duration::from_millis(50));
                }
            }
            Message::Log { level, text } => {
                let level = match level {
                    0 | 1 => log::Level::Error,
                    2 => log::Level::Warn,
                    3 => log::Level::Info,
                    _ => log::Level::Debug,
                };
                log::log!(target: "guest", level, "{name}: {}", text.chars().take(1024).collect::<String>());
            }
            Message::SurfaceRelease { slot } => {
                if self.cube.as_ref().and_then(|c| c.layout().camera_slot()) == Some(slot) {
                    self.camera_slot_free.store(true, Ordering::SeqCst);
                }
            }
            Message::Error { code, text } => log::warn!("{name}: guest agent error {code}: {}", text.chars().take(1024).collect::<String>()),
            _ => {}
        }
        if changed {
            self.emit(MachineEvent::GuestChanged);
        }
    }

    /// Carries the camera to each guest agent that can show one, from when it is ready
    /// until the guest resets; the camera is let go in between.
    fn camera_loop(&self, cube: &CubeHost, path: &Path, width: u32, height: u32, fps: u32) {
        let Some(slot) = cube.layout().camera_slot() else {
            log::warn!("the CUBE shared memory is too small for a camera: give it 32 MiB or more");
            return;
        };
        let name = &self.entry.config.name;
        // Said once until the camera works again; retried more slowly each time.
        let mut failing = false;
        let mut backoff = Duration::from_secs(2);
        while !self.is_stopped() {
            // Wait for an agent that can show a camera.
            while !self.is_stopped() && (!cube.guest_ready() || cube.features() & features::CAMERA == 0) {
                std::thread::sleep(Duration::from_millis(500));
            }
            if self.is_stopped() {
                return;
            }
            match camera::Camera::open(path, width, height, fps) {
                Ok(mut cam) => {
                    failing = false;
                    backoff = Duration::from_secs(2);
                    if let Err(e) = self.camera_session(cube, &mut cam, slot, fps) {
                        log::warn!("{name}: camera: {e}");
                    } else {
                        continue;
                    }
                }
                Err(e) => {
                    if !failing {
                        self.emit(MachineEvent::Notice(format!("{name}: the camera {} cannot be used: {e}", path.display())));
                    }
                    failing = true;
                }
            }
            // A camera that failed is tried again later (it may have been unplugged).
            let until = Instant::now() + backoff;
            while !self.is_stopped() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(500));
            }
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    }

    /// Sends frames of `cam` to the guest until the machine stops or the guest resets (`Ok`)
    /// or the camera fails.
    fn camera_session(&self, cube: &CubeHost, cam: &mut camera::Camera, slot: u32, fps: u32) -> std::io::Result<()> {
        // The agent starts afresh: the slot is the host's to write.
        self.camera_slot_free.store(true, Ordering::SeqCst);
        let start = Message::CameraStart { width: cam.width, height: cam.height, fourcc: cam.fourcc, fps };
        if cube.send(&start, Duration::from_secs(1)).is_err() {
            return Ok(());
        }
        let mut seq = 0u64;
        let interval = Duration::from_millis(1000 / fps as u64 / 2);
        let mut last_sent = Instant::now() - Duration::from_secs(1);
        let mut result = Ok(());
        while !self.is_stopped() && cube.guest_ready() {
            let frame = cam.next_frame(Duration::from_millis(500), |data| {
                if last_sent.elapsed() < interval {
                    return None;
                }
                // The guest is still reading the last frame. Its release may have been lost
                // (it sends it without waiting for room): after a second, the slot is taken
                // back anyway.
                if !self.camera_slot_free.load(Ordering::SeqCst) && last_sent.elapsed() < Duration::from_secs(1) {
                    return None;
                }
                self.camera_slot_free.store(false, Ordering::SeqCst);
                cube.write_slot(slot, data).then_some(data.len())
            });
            match frame {
                Ok(Some(Some(len))) => {
                    seq += 1;
                    last_sent = Instant::now();
                    if cube.send(&Message::CameraFrame { slot, len: len as u32, seq }, Duration::from_millis(20)).is_err() {
                        // Never announced: the guest does not read it.
                        self.camera_slot_free.store(true, Ordering::SeqCst);
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        let _ = cube.send(&Message::CameraStop, Duration::from_millis(100));
        result
    }

    fn cleanup(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        self.set_state(RunState::Stopped);
        if let Some(rfb) = self.rfb.lock().take() {
            rfb.close();
        }
        if let Some(mut s) = self.cube_server.lock().take() {
            s.stop();
        }
        for s in self.sidecars.lock().drain(..) {
            s.terminate(Duration::from_secs(2));
        }
        let _ = std::fs::remove_dir_all(&self.run.dir);
    }

    /// What QEMU uses now. Call it about once a second: the CPU share is measured between
    /// calls.
    pub fn usage(&self) -> Usage {
        let mut u = self.usage.lock();
        let Some((ticks, memory)) = proc_usage(self.qemu.pid()) else { return u.2 };
        let now = Instant::now();
        let elapsed = now.duration_since(u.0).as_secs_f32();
        // SAFETY: sysconf cannot fail for this name.
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f32;
        let cpu = if u.1 == 0 || elapsed <= 0.0 { 0.0 } else { (ticks.saturating_sub(u.1)) as f32 / hz / elapsed };
        *u = (now, ticks, Usage { cpu, memory });
        u.2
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

    /// Asks the guest to restart: through the agent when it runs, else a hard reset.
    pub fn reboot(&self) -> Result<(), crate::qmp::QmpError> {
        if let Some(cube) = &self.cube
            && cube.features() & features::POWER != 0
            && cube.send(&Message::Power { action: PowerAction::Reboot }, Duration::from_millis(500)).is_ok()
        {
            return Ok(());
        }
        self.reset()
    }

    /// Turns the machine off at once: QEMU quits, and is killed if it does not.
    pub fn force_off(&self) {
        self.quit_requested.store(true, Ordering::SeqCst);
        self.set_state(RunState::Stopping);
        self.signal.notify();
        // QEMU quits at once when asked; a QEMU that does not answer or does not exit is ended.
        // A QEMU that does not answer quickly is not waited for: it is ended.
        let asked = self.qmp.execute_with_timeout("quit", serde_json::Value::Null, Duration::from_secs(2)).is_ok();
        if !asked || self.qemu.wait(Some(Duration::from_secs(10))).is_none() {
            self.qemu.terminate(Duration::from_secs(3));
        }
    }

    /// Shuts the guest down and waits up to `timeout` for it; turns it off after that.
    /// Returns whether it shut down by itself.
    pub fn shutdown_and_wait(&self, timeout: Duration) -> bool {
        if self.is_stopped() {
            return true;
        }
        // A paused guest cannot react to the request.
        if self.state() == RunState::Paused {
            let _ = self.resume();
        }
        self.set_state(RunState::Stopping);
        self.signal.notify();
        if self.shutdown().is_ok() && self.qemu.wait(Some(timeout)).is_some() {
            return true;
        }
        self.force_off();
        false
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

    /// The QEMU ID of a hot-plugged USB device.
    pub fn usb_device_id(vendor: u16, product: u16) -> String {
        format!("hotusb-{vendor:04x}-{product:04x}")
    }

    /// Whether a USB device chosen by vendor and product is plugged in: since the start, or
    /// while the machine runs.
    pub fn usb_attached(&self, vendor: u16, product: u16) -> bool {
        self.started_usb.lock().iter().any(|(id, _)| *id == (vendor, product)) || self.hotplugged.lock().contains(&Self::usb_device_id(vendor, product))
    }

    /// Plugs a host USB device into the running machine.
    pub fn attach_usb(&self, vendor: u16, product: u16) -> Result<(), crate::qmp::QmpError> {
        let id = Self::usb_device_id(vendor, product);
        self.qmp.execute("device_add", json!({"driver": "usb-host", "id": id, "bus": "xhci.0", "vendorid": vendor, "productid": product}))?;
        self.hotplugged.lock().push(id);
        self.signal.notify();
        Ok(())
    }

    /// Unplugs a USB device plugged in with [`Machine::attach_usb`], or one of the
    /// configuration that the machine started with.
    pub fn detach_usb(&self, vendor: u16, product: u16) -> Result<(), crate::qmp::QmpError> {
        let started = self.started_usb.lock().iter().find(|(id, _)| *id == (vendor, product)).map(|(_, qemu_id)| qemu_id.clone());
        let id = started.unwrap_or_else(|| Self::usb_device_id(vendor, product));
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
            && text.len() + 64 <= cube_protocol::ring::MAX_RECORD as usize
        {
            let _ = cube.send(&Message::ClipboardText { text }, Duration::from_millis(100));
        }
    }

    /// Asks the guest for a screen of this size. Returns whether someone took the request;
    /// when nobody did (the guest agent has not connected yet), ask again later.
    pub fn resize_display(&self, width: u32, height: u32, scale_permille: u32) -> bool {
        if !self.entry.config.cube.auto_resize {
            return true;
        }
        let mut taken = false;
        if let Some(rfb) = self.rfb() {
            let _ = rfb.resize(width, height);
        }
        if let Some(cube) = &self.cube
            && cube.features() & features::DISPLAY_RESIZE != 0
        {
            taken = cube.send(&Message::DisplayResize { width, height, scale_permille }, Duration::from_millis(50)).is_ok();
        }
        taken
    }

    /// Whether input goes through the guest agent (its capture is shown) rather than QEMU.
    fn agent_input(&self) -> Option<&CubeHost> {
        let cube = self.cube.as_ref()?;
        let shown = self.display.as_ref().is_some_and(|d| d.source() == Source::Agent);
        let qemu_gone = self.rfb.lock().is_none();
        (cube.features() & features::INPUT_INJECT != 0 && (shown || qemu_gone)).then_some(cube)
    }

    /// A key went down or up: `evdev` is its Linux key code, `keysym` the X keysym it types
    /// (for displays without scan codes; 0 for none).
    pub fn key(&self, evdev: u16, keysym: u32, down: bool) {
        if let Some(cube) = self.agent_input() {
            let _ = cube.send(&Message::Key { code: evdev, pressed: down }, Duration::from_millis(20));
        } else if let Some(rfb) = self.rfb() {
            let _ = rfb.key(cube_protocol::keymap::scancode_from_evdev(evdev), keysym, down);
        }
    }

    /// Presses keys in order and releases them in reverse: Ctrl+Alt+Delete and the like.
    pub fn key_combo(&self, evdev: &[u16]) {
        for &k in evdev {
            self.key(k, 0, true);
        }
        for &k in evdev.iter().rev() {
            self.key(k, 0, false);
        }
    }

    /// The pointer is at (x, y) on the screen, in its pixels, with `buttons` held
    /// ([`crate::rfb::button`]).
    pub fn pointer(&self, x: u32, y: u32, buttons: u8) {
        if let Some(cube) = self.agent_input() {
            let (w, h) = self.display.as_ref().map(|d| d.size()).unwrap_or((1, 1));
            let ax = (x as u64 * 65535 / (w.max(2) as u64 - 1)).min(65535) as u16;
            let ay = (y as u64 * 65535 / (h.max(2) as u64 - 1)).min(65535) as u16;
            let _ = cube.send(&Message::Pointer { x: ax, y: ay, buttons: buttons as u32 }, Duration::from_millis(20));
        } else if let Some(rfb) = self.rfb() {
            let _ = rfb.pointer(x, y, buttons);
        }
    }

    /// Wheel notches at (x, y): negative `dy` is up, negative `dx` left.
    pub fn scroll(&self, x: u32, y: u32, dx: i32, dy: i32) {
        if let Some(cube) = self.agent_input() {
            let _ = cube.send(&Message::Scroll { dx: dx * 120, dy: dy * 120 }, Duration::from_millis(20));
        } else if let Some(rfb) = self.rfb() {
            let _ = rfb.scroll(x, y, dx, dy);
        }
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        if !self.is_stopped() {
            self.quit_requested.store(true, Ordering::SeqCst);
            self.qemu.terminate(Duration::from_secs(3));
        }
        self.cleanup();
    }
}

/// Creates a disk image with `qemu-img`: qcow2 with lazy refcounts and preallocated
/// metadata, which grows without the cost of allocating metadata at write time.
pub fn create_disk(path: &Path, size_gib: u64, format: vcube_core::config::DiskFormat) -> std::io::Result<()> {
    let program = host::find_program("qemu-img").ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "qemu-img is not installed"))?;
    if path.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, format!("{} exists", path.display())));
    }
    let qcow2 = format == vcube_core::config::DiskFormat::Qcow2;
    // zstd compression needs QEMU 5.1 built with zstd; without either, the image is made
    // with the default compression instead of not at all.
    let options: &[Option<&str>] = if qcow2 {
        &[
            Some("cluster_size=64k,lazy_refcounts=on,preallocation=metadata,compression_type=zstd"),
            Some("cluster_size=64k,lazy_refcounts=on,preallocation=metadata"),
            Some("cluster_size=64k"),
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
        let out = cmd.arg(path).arg(format!("{size_gib}G")).stdin(Stdio::null()).output()?;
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

    #[test]
    fn locks_are_exclusive() {
        let dir = std::env::temp_dir().join(format!("vcube-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!running_elsewhere(&dir));
        let lock = lock_dir(&dir).unwrap();
        // flock locks belong to the open file: a second open conflicts, also in this process.
        assert!(matches!(lock_dir(&dir), Err(StartError::AlreadyRunning)));
        assert!(running_elsewhere(&dir));
        drop(lock);
        assert!(!running_elsewhere(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn listening_sockets() {
        let table = "Num       RefCount Protocol Flags    Type St Inode Path\n\
                     0000000000000000: 00000002 00000000 00010000 0001 01  4242 /run/a b/net0.sock\n\
                     0000000000000000: 00000003 00000000 00000000 0001 03 51234 /run/a b/qmp.sock\n\
                     0000000000000000: 00000003 00000000 00000000 0001 03 51235\n";
        assert!(listening_in(table, "/run/a b/net0.sock"));
        // Connected, not listening.
        assert!(!listening_in(table, "/run/a b/qmp.sock"));
        assert!(!listening_in(table, "/run/a b/net1.sock"));
        assert!(!listening_in(table, ""));
        // This process's own listener.
        let dir = std::env::temp_dir().join(format!("vcube-listen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.sock");
        assert!(!listening(&path));
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        assert!(listening(&path));
        drop(listener);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn usage_of_this_process() {
        let (ticks, rss) = proc_usage(std::process::id()).unwrap();
        assert!(rss > 0);
        let _ = ticks;
    }
}
