//! The engine's API: JSON messages, one a line, over a Unix socket.
//!
//! A client sends requests, `{"id": 1, "method": "vm.start", "params": {...}}`, and the engine
//! answers each with `{"id": 1, "result": ...}` or `{"id": 1, "error": {"code": ..., "message":
//! ...}}`. Answers may come in another order than the requests: the engine runs each request
//! on its own, so a slow one (starting a machine, installing packages) holds up no other.
//! A request without an `id` is a notification: it gets no answer (input events use these).
//!
//! After `events.subscribe`, the engine also sends events, `{"event": {...}}`, whenever
//! something changes. After `display.open`, the connection carries one machine's screen:
//! `display.wait` answers when the picture changes, and `input.*` notifications go to the
//! guest. The picture itself is in shared memory, a file in the machine's runtime directory
//! that the client maps ([`ScreenHeader`]).

use crate::config::{DiskBus, DiskFormat, GuestOs, VmConfig};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use uuid::Uuid;

/// Bumped when a change would break clients of an older version.
pub const PROTOCOL_VERSION: u32 = 1;

/// The method names.
pub mod method {
    pub const HELLO: &str = "engine.hello";
    pub const SHUTDOWN: &str = "engine.shutdown";
    pub const SUBSCRIBE: &str = "events.subscribe";

    pub const VM_LIST: &str = "vm.list";
    pub const VM_GET: &str = "vm.get";
    pub const VM_CREATE: &str = "vm.create";
    pub const VM_UPDATE: &str = "vm.update";
    pub const VM_DELETE: &str = "vm.delete";
    pub const VM_CLONE: &str = "vm.clone";
    pub const VM_IMPORT: &str = "vm.import";
    pub const VM_START: &str = "vm.start";
    pub const VM_STOP: &str = "vm.stop";
    pub const VM_REBOOT: &str = "vm.reboot";
    pub const VM_RESET: &str = "vm.reset";
    pub const VM_PAUSE: &str = "vm.pause";
    pub const VM_RESUME: &str = "vm.resume";
    pub const VM_KEYS: &str = "vm.keys";
    pub const VM_TYPE: &str = "vm.type";
    pub const VM_SCREENSHOT: &str = "vm.screenshot";
    pub const VM_CLIPBOARD: &str = "vm.clipboard";
    pub const VM_RESIZE_DISPLAY: &str = "vm.resize_display";
    pub const VM_USB_ATTACH: &str = "vm.usb.attach";
    pub const VM_USB_DETACH: &str = "vm.usb.detach";
    pub const VM_MEDIA: &str = "vm.media";
    pub const VM_DISK_ADD: &str = "vm.disk.add";
    pub const VM_DISK_RESIZE: &str = "vm.disk.resize";
    pub const VM_DISK_REMOVE: &str = "vm.disk.remove";
    pub const VM_SNAPSHOT_LIST: &str = "vm.snapshot.list";
    pub const VM_SNAPSHOT_CREATE: &str = "vm.snapshot.create";
    pub const VM_SNAPSHOT_REVERT: &str = "vm.snapshot.revert";
    pub const VM_SNAPSHOT_DELETE: &str = "vm.snapshot.delete";
    pub const VM_LOG: &str = "vm.log";
    pub const VM_COMMAND_LINE: &str = "vm.command_line";
    pub const VM_HEADSET: &str = "vm.headset";

    pub const HOST_INFO: &str = "host.info";
    pub const HOST_DEVICES: &str = "host.devices";
    pub const HOST_FIX: &str = "host.fix";

    pub const DISPLAY_OPEN: &str = "display.open";
    pub const DISPLAY_WAIT: &str = "display.wait";
    pub const INPUT_KEY: &str = "input.key";
    pub const INPUT_POINTER: &str = "input.pointer";
    pub const INPUT_SCROLL: &str = "input.scroll";
}

/// A request, or with no `id`, a notification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    pub method: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub params: Value,
}

/// What the engine sends: an answer or an event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ServerMessage {
    Event { event: Box<Event> },
    Response(Response),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiError>,
}

/// What went wrong, for a program (`code`) and for a person (`message`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The request is malformed, or names a method that does not exist.
    BadRequest,
    /// No machine (or disk, snapshot, device…) of that name or ID.
    NotFound,
    /// The values are not valid: the message says which.
    Invalid,
    /// Not possible in the machine's state (running, stopped…).
    State,
    /// The host lacks something; `host.info` says how to get it.
    Host,
    /// Reading or writing a file failed.
    Io,
    /// The user refused to authorize it.
    Denied,
    /// Anything else: a bug.
    Internal,
}

/// Whether a machine runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineState {
    #[default]
    Stopped,
    /// Its parts are being started.
    Starting,
    Running,
    Paused,
    /// Asked to shut down; the guest is shutting down.
    Stopping,
}

impl MachineState {
    /// QEMU runs: it can be paused, turned off, shown.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Paused | Self::Stopping)
    }
}

/// What a machine uses of the host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// CPU time, as a share of one host CPU (1.0 = one CPU busy).
    pub cpu: f32,
    /// Resident memory of QEMU, in bytes.
    pub memory: u64,
    /// Disk reads and writes, in bytes per second.
    pub disk_read: u64,
    pub disk_write: u64,
}

/// What the guest agent told about the guest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuestInfo {
    /// The agent is connected.
    pub connected: bool,
    pub agent: String,
    pub os_name: String,
    pub kernel: String,
    pub hostname: String,
    pub addresses: Vec<String>,
    pub gpu_renderer: String,
    pub gpu_driver: String,
    /// Graphics APIs the guest has, by name.
    pub gpu_apis: Vec<String>,
    pub logged_in: bool,
    pub locked: bool,
    /// What the agent can do, by name: clipboard, resize, power, capture...
    pub features: Vec<String>,
}

/// A machine in the library.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MachineSummary {
    pub id: Uuid,
    pub name: String,
    pub os: GuestOs,
    #[serde(default)]
    pub description: String,
    pub state: MachineState,
    pub vcpus: u32,
    pub memory_mib: u64,
    #[serde(default)]
    pub autostart: bool,
    /// The machine shows its screen through the engine (`display.open`).
    pub has_display: bool,
    /// When it started, in seconds since the Unix epoch.
    #[serde(default)]
    pub started_at: Option<u64>,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub guest: GuestInfo,
    /// What the machine started without, or what changed while it ran: one sentence each.
    #[serde(default)]
    pub notices: Vec<String>,
    /// Why it stopped, when it failed.
    #[serde(default)]
    pub last_error: Option<String>,
    /// A problem with its configuration file; the machine cannot start until it is fixed.
    #[serde(default)]
    pub config_error: Option<String>,
}

/// A disk image of a machine, as it is on the host.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DiskInfo {
    pub index: usize,
    pub path: PathBuf,
    pub exists: bool,
    pub format: String,
    /// The size the guest sees, in bytes.
    pub virtual_size: u64,
    /// The space it takes on the host, in bytes.
    pub actual_size: u64,
}

/// What runs for a machine.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuntimeInfo {
    pub qemu: PathBuf,
    pub qemu_version: String,
    pub pid: u32,
    /// `kvm`, or `tcg` when the host has no KVM (much slower).
    pub accelerator: String,
    pub run_dir: PathBuf,
    /// USB devices plugged in now, as `vvvv:pppp`.
    pub usb: Vec<String>,
    /// The headset shows the screen.
    pub headset: bool,
}

/// Everything about one machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineDetails {
    pub summary: MachineSummary,
    pub config: VmConfig,
    pub dir: PathBuf,
    pub disks: Vec<DiskInfo>,
    pub runtime: Option<RuntimeInfo>,
}

/// `vm.create`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CreateParams {
    pub name: String,
    pub os: GuestOs,
    /// Virtual CPUs; 0 picks a share of the host's.
    pub vcpus: u32,
    /// Memory in MiB; 0 picks a share of the host's.
    pub memory_mib: u64,
    /// A new disk of this many GiB; 0 for none.
    pub disk_gib: u64,
    pub disk_bus: Option<DiskBus>,
    /// An existing disk image to use (copied into the machine when `copy_disk`).
    pub existing_disk: Option<PathBuf>,
    pub copy_disk: bool,
    /// An installer CD.
    pub iso: Option<PathBuf>,
    /// Secure Boot on or off, in place of the default for `os` (UEFI machines only).
    pub secure_boot: Option<bool>,
    /// Start it when it has been made.
    pub start: bool,
    /// A whole configuration to start from, instead of the defaults for `os` (its ID is
    /// replaced).
    pub config: Option<VmConfig>,
}

/// `vm.update`'s answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateResult {
    pub machine: MachineDetails,
    /// The machine runs: the change takes effect at its next start.
    pub restart_required: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopMode {
    /// Ask the guest to shut down (through the agent, else ACPI).
    #[default]
    Shutdown,
    /// Turn it off at once, like pulling the plug.
    PowerOff,
}

/// `vm.stop`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StopParams {
    pub id: String,
    pub mode: StopMode,
    /// Answer when the machine has stopped; with `Shutdown`, turn it off after `timeout_s`.
    pub wait: bool,
    pub timeout_s: Option<u64>,
}

/// A snapshot of a stopped machine's disks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub name: String,
    /// Seconds since the Unix epoch.
    pub created: u64,
    /// The disks that have it.
    pub disks: Vec<usize>,
}

/// `vm.disk.add`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskAddParams {
    pub id: String,
    /// A new image of this size; 0 to add `existing`.
    pub size_gib: u64,
    pub existing: Option<PathBuf>,
    pub bus: Option<DiskBus>,
    pub format: Option<DiskFormat>,
}

/// A host device, for the lists that settings and the CLI offer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PciDeviceInfo {
    pub address: String,
    pub name: String,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class: u32,
    pub driver: Option<String>,
    pub iommu_group: Option<u32>,
    pub is_gpu: bool,
    /// Bound to vfio-pci (ready to pass through).
    pub vfio: bool,
    /// The host uses it (its display, its disk…): passing it through would take it away.
    pub in_use: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsbDeviceInfo {
    /// `vvvv:pppp`.
    pub id: String,
    /// `bus-port.port`.
    pub port: String,
    pub name: String,
    pub is_hub: bool,
    /// A VR headset or controller.
    pub vr: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CameraInfo {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RenderNodeInfo {
    pub path: PathBuf,
    pub name: String,
    pub usable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HostDevices {
    pub pci: Vec<PciDeviceInfo>,
    pub usb: Vec<UsbDeviceInfo>,
    pub cameras: Vec<CameraInfo>,
    pub render_nodes: Vec<RenderNodeInfo>,
    /// Network bridges a machine can join.
    pub bridges: Vec<String>,
    /// Tap devices.
    pub taps: Vec<String>,
}

/// A QEMU found on the host.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QemuInfo {
    pub path: PathBuf,
    pub version: String,
    /// Optional parts it was built with, by name: `virgl`, `venus`, `vfio-user`, `gtk`,
    /// `egl-headless`, `pipewire`…
    pub features: Vec<String>,
    /// The one machines run with, unless one needs what only another has.
    pub preferred: bool,
}

/// One thing a machine may ask of the host, and whether this host has it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Capability {
    /// `kvm`, `3d`, `venus`, `uefi`, `secure-boot`, `tpm`, `network`, `sound`, `cube`,
    /// `qemu-window`, `passthrough`, `hugepages`, `io-uring`, `sandbox`, `vhost-net`, `camera`…
    pub id: String,
    pub available: bool,
    /// What it is for, or what is missing.
    pub detail: String,
    pub fix: Option<Fix>,
}

/// How to get something the host lacks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub id: String,
    /// What it does, for a person.
    pub description: String,
    /// Packages to install, with the distribution's names.
    pub packages: Vec<String>,
    /// The command it runs, for a person to run by hand instead.
    pub command: String,
    /// The engine can run it (asking for authorization).
    pub automatic: bool,
    /// It takes effect at the next login (a new group).
    pub relogin: bool,
}

/// `host.info`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HostReport {
    pub arch: String,
    pub cpus: u32,
    pub cpu_model: String,
    pub memory_mib: u64,
    pub kernel: String,
    pub distro: String,
    pub qemu: Vec<QemuInfo>,
    pub capabilities: Vec<Capability>,
    pub firmware: Vec<String>,
    pub hugepages_free_mib: u64,
    pub hugepages_total_mib: u64,
    pub tools_iso: Option<PathBuf>,
    pub xr_runtime: Option<String>,
    /// The package manager fixes install with.
    pub package_manager: Option<String>,
}

/// `host.fix`'s answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FixResult {
    pub ok: bool,
    pub output: String,
    pub relogin: bool,
}

/// `display.open` and `display.wait`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// Bumped with every change of the picture.
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    /// The shared memory holding the picture. It changes when the size does: map the new
    /// file then (the old one stays valid until unmapped).
    pub shm: PathBuf,
    /// Rectangles that changed since the `after` of the request, `[x, y, w, h]`; empty means
    /// everything.
    pub damage: Vec<[u32; 4]>,
    /// The picture comes from the guest agent (a passed-through GPU), not QEMU.
    pub agent: bool,
    /// There is a picture (false before the first, or while QEMU's display reconnects).
    pub ready: bool,
    /// The machine has stopped: no more pictures will come.
    pub closed: bool,
}

/// Layout of a screen's shared memory file: this header, then BGRX pixels at
/// [`ScreenHeader::PIXELS_OFFSET`], `stride` bytes a row.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct ScreenHeader {
    /// [`ScreenHeader::MAGIC`].
    pub magic: u32,
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub _reserved: u32,
    /// Bumped (release) after every write of the pixels.
    pub seq: u64,
}

impl ScreenHeader {
    pub const MAGIC: u32 = u32::from_le_bytes(*b"VCSC");
    pub const VERSION: u32 = 1;
    pub const PIXELS_OFFSET: usize = 4096;
}

/// `events.subscribe`'s events.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A machine was created or imported.
    MachineAdded {
        machine: MachineSummary,
    },
    /// A machine's state, configuration, guest or notices changed.
    MachineChanged {
        machine: MachineSummary,
    },
    MachineRemoved {
        id: Uuid,
    },
    /// Usage figures, every two seconds for running machines.
    Stats {
        id: Uuid,
        usage: Usage,
    },
    /// Something to tell the user.
    Notice {
        id: Option<Uuid>,
        level: NoticeLevel,
        text: String,
    },
    /// The guest's clipboard changed.
    Clipboard {
        id: Uuid,
        text: String,
    },
    /// A long task's progress (creating disks, installing packages).
    Progress {
        task: String,
        text: String,
        fraction: Option<f32>,
        done: bool,
    },
    /// What the host has changed (a fix was installed).
    HostChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Info,
    Warning,
    Error,
}

/// Mouse buttons in `input.pointer`.
pub mod button {
    pub const LEFT: u8 = 1 << 0;
    pub const MIDDLE: u8 = 1 << 1;
    pub const RIGHT: u8 = 1 << 2;
    pub const BACK: u8 = 1 << 5;
    pub const FORWARD: u8 = 1 << 6;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip() {
        let r = Request { id: Some(3), method: method::VM_START.into(), params: serde_json::json!({"id": "x"}) };
        let text = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), r);
        let n: Request = serde_json::from_str(r#"{"method":"input.key","params":{"evdev":30,"down":true}}"#).unwrap();
        assert_eq!(n.id, None);

        let ok = ServerMessage::Response(Response { id: 1, result: Some(serde_json::json!(true)), error: None });
        let text = serde_json::to_string(&ok).unwrap();
        assert_eq!(text, r#"{"id":1,"result":true}"#);
        assert_eq!(serde_json::from_str::<ServerMessage>(&text).unwrap(), ok);
        let err = ServerMessage::Response(Response { id: 2, result: None, error: Some(ApiError::new(ErrorCode::NotFound, "no")) });
        let text = serde_json::to_string(&err).unwrap();
        assert!(text.contains("\"not_found\""));
        assert_eq!(serde_json::from_str::<ServerMessage>(&text).unwrap(), err);
        let ev = ServerMessage::Event { event: Box::new(Event::MachineRemoved { id: Uuid::nil() }) };
        let text = serde_json::to_string(&ev).unwrap();
        assert!(text.starts_with(r#"{"event":{"type":"machine_removed""#), "{text}");
        assert_eq!(serde_json::from_str::<ServerMessage>(&text).unwrap(), ev);
    }

    #[test]
    fn header_is_32_bytes() {
        assert_eq!(std::mem::size_of::<ScreenHeader>(), 32);
    }
}
