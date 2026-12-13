//! The host's hardware and software, as far as running virtual machines needs: whether KVM
//! and the IOMMU work, the devices that can be passed through, GPUs, cameras, firmware and
//! the QEMU binary.

pub mod firmware;
pub mod media;
pub mod pci;
pub mod usb;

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

/// A summary of what the host can do.
#[derive(Clone, Debug)]
pub struct HostCapabilities {
    /// `/dev/kvm` can be opened.
    pub kvm: bool,
    /// The IOMMU is on (there are IOMMU groups): PCI passthrough can work.
    pub iommu: bool,
    /// The QEMU binary, and its version.
    pub qemu: Option<(PathBuf, String)>,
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
        let qemu = find_program("qemu-system-x86_64").map(|p| {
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
        let hp = |name: &str| read_trim(&Path::new("/sys/kernel/mm/hugepages/hugepages-2048kB").join(name)).and_then(|v| v.parse().ok()).unwrap_or(0);
        Self {
            kvm: accessible(Path::new("/dev/kvm")),
            iommu: std::fs::read_dir("/sys/kernel/iommu_groups").map(|mut d| d.next().is_some()).unwrap_or(false),
            qemu,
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
            out.push("qemu-system-x86_64 was not found".to_owned());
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
            virgl: devices.contains("\"virtio-vga-gl\""),
            vfio_user: devices.contains("\"vfio-user-pci\""),
            netdev_passt: netdevs.lines().any(|l| l.trim() == "passt"),
            virtio_sound: devices.contains("\"virtio-sound-pci\""),
        }
    }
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
