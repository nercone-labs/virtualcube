//! The configuration of a virtual machine, kept as `vm.toml` in its directory.
//!
//! The same structure travels through the engine's API as JSON, so clients edit a
//! machine by changing fields of this and sending it back.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;
use uuid::Uuid;

/// Why a configuration cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("invalid configuration: {0}")]
    Invalid(String),
    #[error("cannot read configuration: {0}")]
    Parse(String),
}

/// Everything VirtualCUBE knows about one virtual machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VmConfig {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub os: GuestOs,
    #[serde(default)]
    pub cpu: CpuConfig,
    #[serde(default)]
    pub memory: MemoryConfig,
    #[serde(default)]
    pub firmware: Firmware,
    #[serde(default)]
    pub disks: Vec<Disk>,
    /// ISO images, attached as CD-ROMs in this order.
    #[serde(default)]
    pub cdroms: Vec<PathBuf>,
    #[serde(default)]
    pub network: Vec<Nic>,
    #[serde(default)]
    pub display: DisplayConfig,
    #[serde(default)]
    pub gpu: GpuConfig,
    #[serde(default)]
    pub passthrough: Passthrough,
    #[serde(default)]
    pub audio: AudioConfig,
    #[serde(default)]
    pub camera: CameraConfig,
    #[serde(default)]
    pub cube: CubeConfig,
    #[serde(default)]
    pub vr: VrConfig,
    /// A note for the user, shown in the library.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Start the machine when the engine starts (at login, with the engine's user service).
    #[serde(default)]
    pub autostart: bool,
    #[serde(default)]
    pub advanced: AdvancedConfig,
}

/// For people who know QEMU.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AdvancedConfig {
    /// The QEMU binary to run this machine with, instead of the one the engine picks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qemu: Option<PathBuf>,
    /// Arguments added to the end of QEMU's command line.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra_args: Vec<String>,
}

/// The guest's operating system, which picks defaults (Hyper-V enlightenments, the disk bus
/// a fresh installer can see, the sound device with built-in drivers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GuestOs {
    #[default]
    Linux,
    Windows,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CpuConfig {
    /// Virtual CPUs.
    pub vcpus: u32,
    /// Threads per core: 2 presents SMT siblings to the guest, which matches host cores
    /// pinned in pairs.
    pub threads: u32,
    /// The CPU model; `host` passes every host feature through.
    pub model: String,
    /// Host CPUs to pin the virtual CPUs to, one per virtual CPU, in order. Empty pins none.
    pub pin: Vec<u32>,
    /// Host CPUs for QEMU's I/O threads and emulator threads. Empty leaves them free.
    pub emulator_pin: Vec<u32>,
}

impl Default for CpuConfig {
    fn default() -> Self {
        Self { vcpus: 4, threads: 1, model: "host".into(), pin: Vec::new(), emulator_pin: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MemoryConfig {
    pub size_mib: u64,
    /// Back the memory with huge pages (`hugetlbfs` through memfd), which cuts TLB misses
    /// and is needed for the largest VFIO mappings to be fast.
    pub hugepages: bool,
    /// Touch all memory at start, so the guest never waits for the host to fault a page in.
    pub prealloc: bool,
    /// A virtio balloon, so the host can take back memory the guest does not use.
    pub balloon: bool,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self { size_mib: 8192, hugepages: false, prealloc: false, balloon: true }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Firmware {
    pub kind: FirmwareKind,
    pub secure_boot: bool,
    /// An emulated TPM 2.0 (swtpm), which Windows 11 requires.
    pub tpm: bool,
}

impl Default for Firmware {
    fn default() -> Self {
        Self { kind: FirmwareKind::Uefi, secure_boot: false, tpm: false }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FirmwareKind {
    #[default]
    Uefi,
    Bios,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disk {
    /// The image, relative to the VM's directory unless absolute.
    pub path: PathBuf,
    #[serde(default)]
    pub format: DiskFormat,
    #[serde(default)]
    pub bus: DiskBus,
    #[serde(default)]
    pub cache: DiskCache,
    /// Pass discards (TRIM) through, so a qcow2 image shrinks when the guest frees blocks.
    #[serde(default = "yes")]
    pub discard: bool,
    #[serde(default)]
    pub readonly: bool,
    /// virtio-blk queues; 0 uses one per virtual CPU.
    #[serde(default)]
    pub queues: u32,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiskFormat {
    #[default]
    Qcow2,
    Raw,
}

impl DiskFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qcow2 => "qcow2",
            Self::Raw => "raw",
        }
    }
}

/// How the guest sees a disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiskBus {
    /// virtio-blk with an I/O thread and multiple queues: the fastest; Windows needs the
    /// virtio drivers.
    #[default]
    Virtio,
    /// NVMe: nearly as fast, and every Windows installer has its driver.
    Nvme,
    /// SATA (AHCI): for guests without either driver.
    Sata,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiskCache {
    /// O_DIRECT, through the host's page cache: no double caching, best with io_uring.
    #[default]
    None,
    Writeback,
    /// Ignore flushes: fast and unsafe, for scratch disks.
    Unsafe,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nic {
    #[serde(default)]
    pub mode: NetMode,
    #[serde(default)]
    pub model: NicModel,
    /// The MAC address; generated when the VM is created.
    pub mac: String,
    /// virtio-net queue pairs (with vhost-net, one kernel thread each); 0 uses one per
    /// virtual CPU, up to 16.
    #[serde(default)]
    pub queues: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "type")]
pub enum NetMode {
    /// User-mode networking through passt: no privileges, NAT, the host's addresses.
    #[default]
    User,
    /// A tap device on a host bridge, through qemu-bridge-helper, with vhost-net.
    Bridge { bridge: String },
    /// An existing tap device, with vhost-net.
    Tap { ifname: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NicModel {
    #[default]
    Virtio,
    /// Intel 82574: has a driver in every Windows installer.
    E1000e,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DisplayConfig {
    pub mode: DisplayMode,
    /// The resolution the guest starts at.
    pub width: u32,
    pub height: u32,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self { mode: DisplayMode::Integrated, width: 1920, height: 1080 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DisplayMode {
    /// In VirtualCUBE's window: QEMU renders (with the GPU, off screen when 3D is on) and
    /// hands frames over a local socket; or, with a passed-through GPU, the guest agent
    /// captures them into the CUBE device's shared memory.
    #[default]
    Integrated,
    /// QEMU's own GTK window with OpenGL, which shows virtio-gpu's output with no copy.
    Window,
    /// No display (servers, or a GPU with its own monitor).
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GpuConfig {
    pub mode: GpuMode,
    /// Vulkan for the guest through virtio-gpu's Venus (Mesa's venus driver in the guest),
    /// on which Mesa also offers OpenGL (Zink) and OpenCL (Rusticl).
    pub venus: bool,
    /// Host memory for virtio-gpu blob resources, in MiB (Venus needs it).
    pub hostmem_mib: u64,
    /// The host render node to use, `/dev/dri/renderD128` for example; empty picks one.
    pub render_node: Option<PathBuf>,
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self { mode: GpuMode::Virtio3d, venus: true, hostmem_mib: 4096, render_node: None }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GpuMode {
    /// A 2D framebuffer (virtio-vga), which every guest can drive.
    Basic,
    /// virtio-gpu with virglrenderer on the host GPU: OpenGL, and Vulkan with Venus.
    #[default]
    Virtio3d,
    /// No emulated GPU: a GPU of `passthrough.pci` (a whole GPU or an SR-IOV virtual
    /// function) is the guest's, with every API its driver has (Direct3D, Vulkan, OpenCL,
    /// HIP, CUDA).
    Passthrough,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Passthrough {
    pub pci: Vec<PciPassthrough>,
    pub usb: Vec<UsbPassthrough>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PciPassthrough {
    /// `0000:01:00.0`.
    pub address: String,
    /// The option ROM to give the guest instead of the device's own.
    #[serde(default)]
    pub rom: Option<PathBuf>,
    /// The guest's primary display adapter (`x-vga`), for a GPU that must show the
    /// firmware's screens.
    #[serde(default)]
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsbPassthrough {
    /// Vendor and product IDs, `046d:c52b`: whichever port the device is in.
    pub id: Option<String>,
    /// Or a port, `3-2.1` (bus 3, port path 2.1): whichever device is in it.
    #[serde(default)]
    pub port: Option<String>,
    /// A name to show.
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AudioConfig {
    pub enabled: bool,
    /// Give the guest the host's microphone.
    pub microphone: bool,
    pub backend: AudioBackend,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self { enabled: true, microphone: false, backend: AudioBackend::PipeWire }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AudioBackend {
    #[default]
    PipeWire,
    PulseAudio,
    Alsa,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CameraConfig {
    /// A host V4L2 camera (`/dev/video0`) whose frames the CUBE device carries to the
    /// guest agent, which shows them as a camera (Linux: v4l2loopback). The host keeps the
    /// camera; for a guest that needs the device itself, pass it through as USB instead.
    pub device: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CubeConfig {
    /// The CUBE device, through which the guest agent works.
    pub enabled: bool,
    /// Its shared memory, in MiB: a power of two from 16 to 1024.
    pub shm_mib: u64,
    pub clipboard: bool,
    pub time_sync: bool,
    /// Follow the window's size.
    pub auto_resize: bool,
    /// Attach the guest tools ISO, from which the guest agent is installed.
    pub tools_iso: bool,
}

impl Default for CubeConfig {
    fn default() -> Self {
        Self { enabled: true, shm_mib: 128, clipboard: true, time_sync: true, auto_resize: true, tools_iso: true }
    }
}

/// VR: headsets for the guest's own VR runtime, and the guest's screen in a headset on
/// the host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct VrConfig {
    /// Pass every VR headset, controller and tracking receiver plugged into the host through
    /// to the guest when it starts (see `host::vr`). The headset's display needs its GPU
    /// passed through as well.
    pub passthrough: bool,
    /// Show the guest's screen in the host's headset through OpenXR when it starts.
    pub show_in_headset: bool,
}

impl VmConfig {
    /// A new machine with the defaults for `os`.
    pub fn new(name: impl Into<String>, os: GuestOs) -> Self {
        let id = Uuid::new_v4();
        let mut config = Self {
            id,
            name: name.into(),
            os,
            cpu: CpuConfig::default(),
            memory: MemoryConfig::default(),
            firmware: Firmware::default(),
            disks: Vec::new(),
            cdroms: Vec::new(),
            network: vec![Nic { mode: NetMode::User, model: NicModel::Virtio, mac: mac_from_uuid(id, 0), queues: 0 }],
            display: DisplayConfig::default(),
            gpu: GpuConfig::default(),
            passthrough: Passthrough::default(),
            audio: AudioConfig::default(),
            camera: CameraConfig::default(),
            cube: CubeConfig::default(),
            vr: VrConfig::default(),
            description: String::new(),
            autostart: false,
            advanced: AdvancedConfig::default(),
        };
        if os == GuestOs::Windows {
            // Windows 11 needs Secure Boot and a TPM; its installer has NVMe and e1000e
            // drivers but no virtio ones; virtio-gpu has no 3D driver for Windows.
            config.firmware = Firmware { kind: FirmwareKind::Uefi, secure_boot: true, tpm: true };
            config.network[0].model = NicModel::E1000e;
            config.gpu = GpuConfig { mode: GpuMode::Basic, venus: false, ..GpuConfig::default() };
        }
        config
    }

    /// Checks what serde cannot: values in range and combinations that work.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let bad = |what: &str| Err(ConfigError::Invalid(what.to_owned()));
        if self.name.trim().is_empty() {
            return bad("the name is empty");
        }
        // A NUL cannot be passed in an argument: QEMU could not even be started.
        let nul = |text: &str| text.contains('\0');
        let path_nul = |path: &std::path::Path| path.as_os_str().as_encoded_bytes().contains(&0);
        let mut paths = self.disks.iter().map(|d| &d.path).chain(&self.cdroms).chain(self.passthrough.pci.iter().filter_map(|p| p.rom.as_ref()));
        if nul(&self.name)
            || nul(&self.cpu.model)
            || paths.any(|p| path_nul(p))
            || self.gpu.render_node.as_deref().is_some_and(path_nul)
            || self.advanced.extra_args.iter().any(|a| nul(a))
            || self.advanced.qemu.as_deref().is_some_and(path_nul)
        {
            return bad("a name or path contains a NUL character");
        }
        // TOML and QEMU's JSON options hold text only.
        let mut paths = self.disks.iter().map(|d| &d.path).chain(&self.cdroms).chain(self.passthrough.pci.iter().filter_map(|p| p.rom.as_ref()));
        if let Some(p) = paths.find(|p| p.to_str().is_none()).or(self.gpu.render_node.as_ref().filter(|p| p.to_str().is_none())) {
            return bad(&format!("the path {} is not valid UTF-8: rename the file", p.display()));
        }
        if let Some(p) = self.camera.device.as_ref().filter(|p| p.to_str().is_none()) {
            return bad(&format!("the path {} is not valid UTF-8", p.display()));
        }
        if self.cpu.model.trim().is_empty() {
            return bad("the CPU model is empty");
        }
        if self.cpu.vcpus == 0 || self.cpu.vcpus > 512 {
            return bad("virtual CPUs must be between 1 and 512");
        }
        if self.cpu.threads == 0 || !self.cpu.vcpus.is_multiple_of(self.cpu.threads) {
            return bad("virtual CPUs must be a multiple of the threads per core");
        }
        if !self.cpu.pin.is_empty() && self.cpu.pin.len() != self.cpu.vcpus as usize {
            return bad("CPU pinning must name one host CPU per virtual CPU");
        }
        if self.memory.size_mib < 128 {
            return bad("memory must be at least 128 MiB");
        }
        if self.memory.size_mib > MAX_MEMORY_MIB {
            return bad("memory must be at most 16 TiB");
        }
        // It is a PCI BAR: a power of two, which the firmware must find room for.
        if self.gpu.hostmem_mib != 0 && (!self.gpu.hostmem_mib.is_power_of_two() || self.gpu.hostmem_mib > MAX_GPU_HOSTMEM_MIB) {
            return bad("the GPU's host memory must be 0, or a power of two up to 64 GiB (in MiB: 256, 512, 1024…)");
        }
        if self.disks.iter().any(|d| d.path.as_os_str().is_empty()) || self.cdroms.iter().any(|p| p.as_os_str().is_empty()) {
            return bad("a disk or CD-ROM has no image path");
        }
        if self.passthrough.pci.iter().any(|p| p.rom.as_ref().is_some_and(|r| r.as_os_str().is_empty())) {
            return bad("a PCI device's option ROM path is empty");
        }
        if self.memory.hugepages && !self.memory.size_mib.is_multiple_of(2) {
            return bad("memory backed by huge pages must be a multiple of 2 MiB");
        }
        if self.firmware.secure_boot && self.firmware.kind != FirmwareKind::Uefi {
            return bad("Secure Boot needs UEFI firmware");
        }
        if self.cube.enabled {
            // Bounded first, so the shift cannot overflow.
            if self.cube.shm_mib > 1024 || cube_protocol::layout::Layout::for_size(self.cube.shm_mib << 20).is_err() {
                return bad("CUBE shared memory must be a power of two from 16 to 1024 MiB");
            }
        }
        let mut macs = Vec::new();
        for nic in &self.network {
            let Some(mac) = parse_mac(&nic.mac) else { return bad(&format!("{} is not a MAC address", nic.mac)) };
            if macs.contains(&mac) {
                return bad(&format!("two network adapters have the MAC address {}", nic.mac));
            }
            macs.push(mac);
            match &nic.mode {
                NetMode::User => {}
                NetMode::Bridge { bridge: name } | NetMode::Tap { ifname: name } => {
                    if !valid_ifname(name) {
                        return bad(&format!("{name:?} is not a network interface name"));
                    }
                }
            }
        }
        if self.gpu.mode == GpuMode::Passthrough && self.passthrough.pci.is_empty() {
            return bad("GPU passthrough needs a PCI device to pass through");
        }
        let mut pci = Vec::new();
        for dev in &self.passthrough.pci {
            let Some(addr) = PciAddress::parse(&dev.address) else { return bad(&format!("{} is not a PCI address", dev.address)) };
            if pci.contains(&addr) {
                return bad(&format!("{} is passed through twice", dev.address));
            }
            pci.push(addr);
        }
        for dev in &self.passthrough.usb {
            match (&dev.id, &dev.port) {
                (Some(id), None) if parse_usb_id(id).is_some() => {}
                (None, Some(port)) if parse_usb_port(port).is_some() => {}
                _ => return bad("a USB device needs either an ID (vvvv:pppp) or a port (bus-port.port)"),
            }
        }
        Ok(())
    }

    /// Reads a configuration from TOML.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    /// Writes the configuration as TOML.
    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("configuration serializes")
    }
}

/// `domain:bus:device.function`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PciAddress {
    pub domain: u16,
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

impl PciAddress {
    /// Parses `0000:01:00.0`, or `01:00.0` in domain 0.
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split(':').collect();
        let (domain, bus, devfn) = match parts.as_slice() {
            [d, b, df] if d.len() == 4 => (u16::from_str_radix(d, 16).ok()?, *b, *df),
            [b, df] => (0, *b, *df),
            _ => return None,
        };
        let (dev, func) = devfn.split_once('.')?;
        let device = u8::from_str_radix(dev, 16).ok()?;
        let function = u8::from_str_radix(func, 16).ok()?;
        if device > 0x1f || function > 7 || bus.len() != 2 || dev.len() != 2 || func.len() != 1 {
            return None;
        }
        Some(Self { domain, bus: u8::from_str_radix(bus, 16).ok()?, device, function })
    }
}

impl fmt::Display for PciAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04x}:{:02x}:{:02x}.{:x}", self.domain, self.bus, self.device, self.function)
    }
}

impl TryFrom<String> for PciAddress {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).ok_or_else(|| format!("{text} is not a PCI address"))
    }
}

impl From<PciAddress> for String {
    fn from(a: PciAddress) -> String {
        a.to_string()
    }
}

/// The most memory a machine can have: 16 TiB, more than any
/// host QEMU runs on has, and far from overflowing when counted in bytes.
pub const MAX_MEMORY_MIB: u64 = 16 << 20;

/// The most host memory virtio-gpu may have for blob resources, in MiB: 64 GiB.
pub const MAX_GPU_HOSTMEM_MIB: u64 = 64 << 10;

/// A Linux network interface name: 1 to 15 bytes, no `/`, `:`, white space or NUL, and
/// not `.` or `..`.
pub fn valid_ifname(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 16
        && name != "."
        && name != ".."
        && !name.bytes().any(|b| b == b'/' || b == b':' || b == 0 || b.is_ascii_whitespace() || b.is_ascii_control())
}

/// A locally administered unicast MAC address derived from the VM's ID, so it stays the same
/// across restarts.
pub fn mac_from_uuid(id: Uuid, index: u8) -> String {
    let b = id.as_bytes();
    format!("52:54:00:{:02x}:{:02x}:{:02x}", b[0], b[1], b[2] ^ index)
}

/// Parses `aa:bb:cc:dd:ee:ff`.
pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let mut out = [0u8; 6];
    let mut parts = text.split(':');
    for byte in &mut out {
        let part = parts.next()?;
        if part.len() != 2 {
            return None;
        }
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Parses `046d:c52b`.
pub fn parse_usb_id(text: &str) -> Option<(u16, u16)> {
    let (v, p) = text.split_once(':')?;
    if v.len() != 4 || p.len() != 4 {
        return None;
    }
    Some((u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(p, 16).ok()?))
}

/// Parses `3-2.1` into the bus and the port path.
pub fn parse_usb_port(text: &str) -> Option<(u32, String)> {
    let (bus, path) = text.split_once('-')?;
    let bus = bus.parse().ok()?;
    if path.is_empty() || !path.split('.').all(|p| p.parse::<u8>().is_ok()) {
        return None;
    }
    Some((bus, path.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_validate_and_round_trip() {
        for os in [GuestOs::Linux, GuestOs::Windows, GuestOs::Other] {
            let config = VmConfig::new("test", os);
            config.validate().unwrap();
            let text = config.to_toml();
            assert_eq!(VmConfig::from_toml(&text).unwrap(), config);
        }
    }

    #[test]
    fn minimal_toml() {
        let config = VmConfig::from_toml(
            r#"
            id = "6f9a2d64-55a8-4a0e-9b8e-0a0b0c0d0e0f"
            name = "minimal"
            "#,
        )
        .unwrap();
        assert_eq!(config.cpu.vcpus, 4);
        assert!(config.network.is_empty());
    }

    #[test]
    fn rejects_bad_values() {
        let mut config = VmConfig::new("x", GuestOs::Linux);
        config.cpu.vcpus = 3;
        config.cpu.threads = 2;
        assert!(config.validate().is_err());
        let mut config = VmConfig::new("x", GuestOs::Linux);
        config.cube.shm_mib = 100;
        assert!(config.validate().is_err());
        let mut config = VmConfig::new("x", GuestOs::Linux);
        config.gpu.mode = GpuMode::Passthrough;
        assert!(config.validate().is_err());
        assert!(VmConfig::from_toml("id = \"6f9a2d64-55a8-4a0e-9b8e-0a0b0c0d0e0f\"\nname = \"x\"\nbogus = 1").is_err());
    }

    #[test]
    fn rejects_what_qemu_would_not_start_with() {
        let base = VmConfig::new("x", GuestOs::Linux);
        let disk = Disk {
            path: "disk.qcow2".into(),
            format: DiskFormat::Qcow2,
            bus: DiskBus::Virtio,
            cache: DiskCache::None,
            discard: true,
            readonly: false,
            queues: 0,
        };
        let mut c = base.clone();
        c.disks.push(disk.clone());
        c.validate().unwrap();
        c.disks[0].path = PathBuf::new();
        assert!(c.validate().is_err());
        let mut c = base.clone();
        c.disks.push(Disk { path: "a\0b".into(), ..disk.clone() });
        assert!(c.validate().is_err());
        let mut c = base.clone();
        c.name = "a\0b".into();
        assert!(c.validate().is_err());
        let mut c = base.clone();
        c.cpu.model = String::new();
        assert!(c.validate().is_err());
        let mut c = base.clone();
        c.memory.size_mib = u64::MAX;
        assert!(c.validate().is_err());
        let mut c = base.clone();
        c.network.push(c.network[0].clone());
        assert!(c.validate().is_err());
        c.network[1].mac = mac_from_uuid(c.id, 1);
        c.validate().unwrap();
        c.network[1].mode = NetMode::Tap { ifname: "a/b".into() };
        assert!(c.validate().is_err());
        c.network[1].mode = NetMode::Bridge { bridge: String::new() };
        assert!(c.validate().is_err());
        c.network[1].mode = NetMode::Bridge { bridge: "virbr0".into() };
        c.validate().unwrap();
        let mut c = base.clone();
        let dev = PciPassthrough { address: "0000:01:00.0".into(), rom: None, primary: false };
        c.passthrough.pci = vec![dev.clone(), PciPassthrough { address: "01:00.0".into(), ..dev }];
        assert!(c.validate().is_err());
        assert!(valid_ifname("vcube0") && valid_ifname("br-lan") && !valid_ifname("a-name-that-is-too-long") && !valid_ifname(".."));
    }

    #[test]
    fn parsers() {
        assert_eq!(parse_mac("52:54:00:ab:cd:ef"), Some([0x52, 0x54, 0, 0xab, 0xcd, 0xef]));
        assert_eq!(parse_mac("52:54:00:ab:cd"), None);
        assert_eq!(parse_mac("52:54:00:ab:cd:ef:00"), None);
        assert_eq!(parse_usb_id("046d:c52b"), Some((0x046d, 0xc52b)));
        assert_eq!(parse_usb_id("46d:c52b"), None);
        assert_eq!(parse_usb_port("3-2.1"), Some((3, "2.1".into())));
        assert_eq!(parse_usb_port("3-"), None);
        let id = Uuid::new_v4();
        assert!(parse_mac(&mac_from_uuid(id, 0)).is_some());
    }

    #[test]
    fn gpu_memory_and_paths() {
        let mut c = VmConfig::new("x", GuestOs::Linux);
        c.gpu.hostmem_mib = 3000;
        assert!(c.validate().is_err());
        c.gpu.hostmem_mib = 0;
        assert!(c.validate().is_ok());
        c.gpu.hostmem_mib = 128 << 10;
        assert!(c.validate().is_err());
        c.gpu.hostmem_mib = 4096;
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            c.cdroms.push(std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b"caf\xe9.iso")));
            assert!(c.validate().is_err());
        }
    }
}
