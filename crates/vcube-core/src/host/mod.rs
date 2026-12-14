//! The host's hardware and software, as far as running virtual machines needs: whether KVM
//! and the IOMMU work, the devices that can be passed through, GPUs, cameras, firmware and
//! the QEMU binary.

pub mod firmware;
pub mod media;
pub mod pci;
pub mod usb;
pub mod vr;

use std::path::{Path, PathBuf};

pub(crate) fn read_trim(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
}

pub(crate) fn read_hex(path: &Path) -> Option<u64> {
    let text = read_trim(path)?;
    u64::from_str_radix(text.trim_start_matches("0x"), 16).ok()
}

/// Whether the current user can read and write `path`.
pub fn accessible(path: &Path) -> bool {
    std::fs::OpenOptions::new().read(true).write(true).open(path).is_ok()
}

/// The host's processor architecture, which is the guest's: KVM runs guests of its own
/// architecture only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

impl Arch {
    /// The architecture this program was built for, which is the host's.
    pub const fn host() -> Self {
        if cfg!(target_arch = "aarch64") { Self::Aarch64 } else { Self::X86_64 }
    }

    /// The name QEMU and firmware descriptors use.
    pub const fn name(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
        }
    }

    /// The QEMU system emulator for this architecture.
    pub fn qemu_binary(self) -> String {
        format!("qemu-system-{}", self.name())
    }
}

/// QEMU's version, `major.minor.micro`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct QemuVersion {
    pub major: u32,
    pub minor: u32,
    pub micro: u32,
}

impl QemuVersion {
    /// Parses the start of `10.1.2 (qemu-10.1.2-1.fc45)` or `9.2.0`.
    pub fn parse(text: &str) -> Option<Self> {
        let first = text.split_whitespace().next()?;
        let mut parts = first.split('.').map(|p| p.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u32>());
        let major = parts.next()?.ok()?;
        let minor = parts.next().and_then(Result::ok).unwrap_or(0);
        let micro = parts.next().and_then(Result::ok).unwrap_or(0);
        Some(Self { major, minor, micro })
    }

    pub const fn at_least(self, major: u32, minor: u32) -> bool {
        self.major > major || (self.major == major && self.minor >= minor)
    }
}

impl std::fmt::Display for QemuVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.micro)
    }
}

/// A summary of what the host can do.
#[derive(Clone, Debug)]
pub struct HostCapabilities {
    pub arch: Arch,
    /// `/dev/kvm` can be opened.
    pub kvm: bool,
    /// The IOMMU is on (there are IOMMU groups): PCI passthrough can work.
    pub iommu: bool,
    /// The QEMU binary, and its version as it prints it.
    pub qemu: Option<(PathBuf, String)>,
    /// That version, parsed.
    pub qemu_version: Option<QemuVersion>,
    /// What that QEMU was built with.
    pub qemu_features: QemuFeatures,
    /// `swtpm`, for an emulated TPM.
    pub swtpm: Option<PathBuf>,
    /// `passt`, for user-mode networking.
    pub passt: Option<PathBuf>,
    /// Free and total huge pages of the default size.
    pub hugepages: (u64, u64),
    /// vhost-net, for fast tap networking.
    pub vhost_net: bool,
    /// Logical CPUs.
    pub cpus: u32,
    /// Memory, in MiB.
    pub memory_mib: u64,
}

impl HostCapabilities {
    pub fn detect() -> Self {
        let arch = Arch::host();
        let qemu = find_program(&arch.qemu_binary()).map(|p| {
            let version = std::process::Command::new(&p)
                .arg("--version")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .and_then(|s| s.lines().next().map(|l| l.trim_start_matches("QEMU emulator version ").to_owned()))
                .unwrap_or_default();
            (p, version)
        });
        let qemu_features = qemu.as_ref().map(|(p, _)| QemuFeatures::probe(p)).unwrap_or_default();
        let qemu_version = qemu.as_ref().and_then(|(_, v)| QemuVersion::parse(v));
        let hp = |name: &str| read_trim(&Path::new("/sys/kernel/mm/hugepages/hugepages-2048kB").join(name)).and_then(|v| v.parse().ok()).unwrap_or(0);
        Self {
            arch,
            kvm: accessible(Path::new("/dev/kvm")),
            iommu: std::fs::read_dir("/sys/kernel/iommu_groups").map(|mut d| d.next().is_some()).unwrap_or(false),
            qemu,
            qemu_version,
            qemu_features,
            swtpm: find_program("swtpm"),
            passt: find_program("passt"),
            hugepages: (hp("free_hugepages"), hp("nr_hugepages")),
            vhost_net: accessible(Path::new("/dev/vhost-net")),
            cpus: std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1),
            memory_mib: meminfo_kib("MemTotal").unwrap_or(0) / 1024,
        }
    }

    /// Problems that keep any VM from starting.
    pub fn blockers(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.kvm {
            out.push("/dev/kvm cannot be opened: enable virtualization in the firmware and add yourself to the kvm group".to_owned());
        }
        if self.qemu.is_none() {
            out.push(format!("{} was not found: install QEMU", self.arch.qemu_binary()));
        }
        out
    }
}

/// Optional parts of QEMU that distributions build differently.
#[derive(Clone, Debug, Default)]
pub struct QemuFeatures {
    /// seccomp (`-sandbox`).
    pub sandbox: bool,
    /// virtio-gpu with virglrenderer (`virtio-vga-gl`).
    pub virgl: bool,
    /// The vfio-user client, for the CUBE device (QEMU 10.1 and later).
    pub vfio_user: bool,
    /// passt as a netdev (QEMU 10.1 and later).
    pub netdev_passt: bool,
    pub virtio_sound: bool,
    /// The block drivers' `aio=io_uring`, which is optional at build time.
    pub aio_io_uring: bool,
    /// The `-audiodev` drivers (pipewire, pa, alsa and the rest are optional at build time).
    pub audio_drivers: Vec<String>,
    /// The `-display` back ends (gtk, egl-headless and the rest are optional at build time).
    pub displays: Vec<String>,
}

impl QemuFeatures {
    pub fn probe(qemu: &Path) -> Self {
        let run = |args: &[&str]| {
            std::process::Command::new(qemu)
                .args(args)
                .stdin(std::process::Stdio::null())
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
                .unwrap_or_default()
        };
        let devices = run(&["-device", "help"]);
        let netdevs = run(&["-netdev", "help"]);
        let aio = aio_modes(qemu);
        let audio = run(&["-audiodev", "help"]);
        let displays = run(&["-display", "help"]);
        Self {
            // The help lists -sandbox even without seccomp; parsing it tells (-version exits
            // right after the options before it are parsed).
            sandbox: std::process::Command::new(qemu)
                .args(["-sandbox", "on", "-version"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success()),
            // virtio-vga-gl exists only where VGA does (x86); virtio-gpu-gl-pci everywhere.
            virgl: devices.contains("\"virtio-vga-gl\"") || devices.contains("\"virtio-gpu-gl-pci\""),
            vfio_user: devices.contains("\"vfio-user-pci\""),
            netdev_passt: netdevs.lines().any(|l| l.trim() == "passt"),
            virtio_sound: devices.contains("\"virtio-sound-pci\""),
            aio_io_uring: aio.iter().any(|m| m == "io_uring"),
            // "Available audio drivers:", then one per line.
            audio_drivers: audio.lines().skip(1).map(str::trim).filter(|l| !l.is_empty() && !l.contains(' ')).map(str::to_owned).collect(),
            // "Available display backend types:", then one per line.
            displays: displays.lines().skip(1).map(str::trim).filter(|l| !l.is_empty() && !l.contains(' ')).map(str::to_owned).collect(),
        }
    }

    /// Whether this QEMU has the `-display` back end `name`. An empty list (the probe failed)
    /// counts as having it, so a probe that breaks does not turn features off.
    pub fn has_display(&self, name: &str) -> bool {
        self.displays.is_empty() || self.displays.iter().any(|d| d == name)
    }

    /// The `-audiodev` driver for `preferred`: that one when this QEMU has it, else the first
    /// it has of PipeWire, PulseAudio and ALSA, else `none` (the guest still has a sound card,
    /// whose output goes nowhere).
    pub fn audio_driver(&self, preferred: crate::config::AudioBackend) -> &'static str {
        use crate::config::AudioBackend;
        let name = |b: AudioBackend| match b {
            AudioBackend::PipeWire => "pipewire",
            AudioBackend::PulseAudio => "pa",
            AudioBackend::Alsa => "alsa",
        };
        [name(preferred), "pipewire", "pa", "alsa"].into_iter().find(|d| self.audio_drivers.iter().any(|have| have == d)).unwrap_or("none")
    }

    /// The fastest `aio` mode for disks opened with O_DIRECT. (`native` is not offered: the
    /// QMP schema lists it even in builds without Linux AIO, so it cannot be probed this way.)
    pub fn direct_aio(&self) -> &'static str {
        if self.aio_io_uring { "io_uring" } else { "threads" }
    }
}

/// The values of QAPI's BlockdevAioOptions in this QEMU's QMP schema, which leaves out
/// io_uring when the build lacks it. The help output does not list them.
fn aio_modes(qemu: &Path) -> Vec<String> {
    use std::io::Write;
    let child = std::process::Command::new(qemu)
        .args(["-machine", "none", "-nodefaults", "-display", "none", "-S", "-qmp", "stdio"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return Vec::new() };
    if let Some(mut stdin) = child.stdin.take() {
        // QEMU quits after the last command, which closes stdout.
        let _ = stdin.write_all(b"{\"execute\":\"qmp_capabilities\"}\n{\"execute\":\"query-qmp-schema\"}\n{\"execute\":\"quit\"}\n");
    }
    let Ok(output) = child.wait_with_output() else { return Vec::new() };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|reply| reply.get("return")?.as_array().cloned())
        .flatten()
        .find(|entry| {
            entry["meta-type"] == "enum"
                && entry["members"].as_array().is_some_and(|m| m.iter().any(|v| v["name"] == "threads"))
                && entry["members"].as_array().is_some_and(|m| m.iter().any(|v| v["name"] == "native" || v["name"] == "io_uring"))
        })
        .and_then(|entry| entry["members"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v["name"].as_str().map(str::to_owned))
        .collect()
}

fn meminfo_kib(key: &str) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.trim().strip_suffix(" kB")?.parse().ok())
}

/// Finds a program on `PATH`, or in the sbin directories distributions keep daemons in.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(["/usr/sbin", "/usr/libexec", "/usr/lib/qemu", "/usr/local/sbin"].map(PathBuf::from))
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qemu_versions() {
        assert_eq!(QemuVersion::parse("10.1.2 (qemu-10.1.2-1.fc45)"), Some(QemuVersion { major: 10, minor: 1, micro: 2 }));
        assert_eq!(QemuVersion::parse("9.2"), Some(QemuVersion { major: 9, minor: 2, micro: 0 }));
        assert_eq!(QemuVersion::parse("v8.2.0-rc1"), Some(QemuVersion { major: 8, minor: 2, micro: 0 }));
        assert_eq!(QemuVersion::parse(""), None);
        let v = QemuVersion::parse("10.1.0").unwrap();
        assert!(v.at_least(10, 1) && v.at_least(9, 9) && !v.at_least(10, 2) && !v.at_least(11, 0));
    }
}
