//! The host's hardware and software, as far as running virtual machines needs: whether KVM
//! and the IOMMU work, the devices that can be passed through, GPUs, cameras, firmware and
//! the QEMU binary.

pub mod firmware;
pub mod media;
pub mod pci;
mod process;
pub mod usb;
pub mod vr;

pub use process::output_with_timeout;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) fn read_trim(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
}

pub(crate) fn read_hex(path: &Path) -> Option<u64> {
    let text = read_trim(path)?;
    u64::from_str_radix(text.trim_start_matches("0x"), 16).ok()
}

/// Whether the tap device `ifname` was made for several queues (`multi_queue`); `None`
/// when there is no such tap.
pub fn tap_multiqueue(ifname: &str) -> Option<bool> {
    /// `IFF_MULTI_QUEUE` of linux/if_tun.h.
    const MULTI_QUEUE: u32 = 0x100;
    let flags = read_trim(&Path::new("/sys/class/net").join(ifname).join("tun_flags"))?;
    let flags = u32::from_str_radix(flags.trim_start_matches("0x"), 16).ok()?;
    Some(flags & MULTI_QUEUE != 0)
}

/// Whether the current user can read and write `path`.
pub fn accessible(path: &Path) -> bool {
    // Opening a FIFO would wait for its other end.
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if std::fs::metadata(path).is_ok_and(|m| m.file_type().is_fifo() || m.file_type().is_socket()) {
            return false;
        }
    }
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

/// One QEMU system emulator on the host, and what it was built with.
#[derive(Clone, Debug, PartialEq)]
pub struct QemuBuild {
    pub path: PathBuf,
    /// Its version as it prints it: `10.1.2 (qemu-10.1.2-1.fc45)`.
    pub version_text: String,
    pub version: Option<QemuVersion>,
    pub features: QemuFeatures,
}

impl QemuBuild {
    /// Runs `path` to find out what it is (cached per build).
    pub fn probe(path: &Path) -> Self {
        let (version_text, features) = probe_cached(path);
        Self { path: path.to_owned(), version: QemuVersion::parse(&version_text), version_text, features }
    }

    /// The optional parts it has, by the names the API uses.
    pub fn feature_names(&self) -> Vec<String> {
        let f = &self.features;
        let mut out: Vec<String> = Vec::new();
        for (has, name) in [
            (f.virgl, "virgl"),
            (f.venus, "venus"),
            (f.vfio_user, "vfio-user"),
            (f.virtio_sound, "virtio-sound"),
            (f.aio_io_uring, "io-uring"),
            (f.sandbox, "sandbox"),
        ] {
            if has {
                out.push(name.into());
            }
        }
        out.extend(f.displays.iter().filter(|d| *d != "none").cloned());
        out.extend(f.audio_drivers.iter().filter(|d| matches!(d.as_str(), "pipewire" | "pa" | "alsa")).cloned());
        out
    }
}

/// A summary of what the host can do.
#[derive(Clone, Debug)]
pub struct HostCapabilities {
    pub arch: Arch,
    /// `/dev/kvm` can be opened.
    pub kvm: bool,
    /// `/dev/kvm` exists (KVM is there, but this user may not open it).
    pub kvm_present: bool,
    /// The IOMMU is on (there are IOMMU groups): PCI passthrough can work.
    pub iommu: bool,
    /// Every QEMU found, the preferred one first.
    pub qemus: Vec<QemuBuild>,
    /// `swtpm`, for an emulated TPM.
    pub swtpm: Option<PathBuf>,
    /// `passt`, for user-mode networking.
    pub passt: Option<PathBuf>,
    /// `qemu-img`, for disk images.
    pub qemu_img: Option<PathBuf>,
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
    /// What this host has. Each QEMU is probed once per build ([`QemuFeatures::probe_cached`]);
    /// `preferred`, when set, is put first.
    pub fn detect(preferred: Option<&Path>) -> Self {
        let arch = Arch::host();
        let mut paths = qemu_candidates(arch);
        if let Some(p) = preferred {
            let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
            paths.retain(|q| *q != p);
            if executable(&p) {
                paths.insert(0, p);
            }
        }
        let qemus: Vec<QemuBuild> = std::thread::scope(|s| {
            let handles: Vec<_> = paths.iter().map(|p| s.spawn(move || QemuBuild::probe(p))).collect();
            handles.into_iter().filter_map(|h| h.join().ok()).filter(|q| q.version.is_some()).collect()
        });
        let hp = |name: &str| read_trim(&Path::new("/sys/kernel/mm/hugepages/hugepages-2048kB").join(name)).and_then(|v| v.parse().ok()).unwrap_or(0);
        Self {
            arch,
            kvm: accessible(Path::new("/dev/kvm")),
            kvm_present: Path::new("/dev/kvm").exists(),
            iommu: std::fs::read_dir("/sys/kernel/iommu_groups").map(|mut d| d.next().is_some()).unwrap_or(false),
            qemus,
            swtpm: find_program("swtpm"),
            passt: find_program("passt"),
            qemu_img: find_program("qemu-img"),
            hugepages: (hp("free_hugepages"), hp("nr_hugepages")),
            vhost_net: accessible(Path::new("/dev/vhost-net")),
            cpus: std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1),
            memory_mib: meminfo_kib("MemTotal").unwrap_or(0) / 1024,
        }
    }

    /// The QEMU machines run with by default.
    pub fn qemu(&self) -> Option<&QemuBuild> {
        self.qemus.first()
    }

    /// User networking goes through passt: it is installed, and `qemu` can connect to it
    /// (the `stream` netdev, QEMU 7.2 and later). VirtualCUBE starts passt itself rather
    /// than through `-netdev passt`, whose QEMU restarts passt while it shuts down, and
    /// crashes doing so.
    pub fn passt_networking(&self, qemu: &QemuBuild) -> bool {
        self.passt.is_some() && qemu.features.has_netdev("stream")
    }

    /// Problems that keep any VM from starting.
    pub fn blockers(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.qemus.is_empty() {
            out.push(format!("{} was not found: install QEMU", self.arch.qemu_binary()));
        }
        out
    }
}

/// Where QEMU system emulators may be: `PATH`, then where distributions, Homebrew and Nix
/// put them. Each once, by its real path, in that order.
pub fn qemu_candidates(arch: Arch) -> Vec<PathBuf> {
    let name = arch.qemu_binary();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).filter(|d| d.is_absolute()).collect();
    let home = dirs::home_dir().unwrap_or_default();
    dirs.extend(
        ["/usr/bin", "/usr/local/bin", "/usr/libexec", "/home/linuxbrew/.linuxbrew/bin", "/run/current-system/sw/bin", "/opt/qemu/bin"].map(PathBuf::from),
    );
    dirs.push(home.join(".nix-profile/bin"));
    dirs.push(home.join(".linuxbrew/bin"));
    let mut files: Vec<PathBuf> = dirs.iter().map(|d| d.join(&name)).collect();
    // RHEL and its rebuilds ship only this.
    files.push("/usr/libexec/qemu-kvm".into());
    let mut out: Vec<PathBuf> = Vec::new();
    for f in files {
        if !executable(&f) {
            continue;
        }
        let real = std::fs::canonicalize(&f).unwrap_or(f);
        if !out.contains(&real) {
            out.push(real);
        }
    }
    out
}

/// Optional parts of QEMU that distributions build differently.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QemuFeatures {
    /// seccomp (`-sandbox`).
    pub sandbox: bool,
    /// virtio-gpu with virglrenderer (`virtio-vga-gl`).
    pub virgl: bool,
    /// The vfio-user client, for the CUBE device (QEMU 10.1 and later).
    pub vfio_user: bool,
    pub virtio_sound: bool,
    /// The block drivers' `aio=io_uring`, which is optional at build time.
    pub aio_io_uring: bool,
    /// The `-audiodev` drivers (pipewire, pa, alsa and the rest are optional at build time).
    pub audio_drivers: Vec<String>,
    /// The `-display` back ends (gtk, egl-headless and the rest are optional at build time).
    pub displays: Vec<String>,
    /// The `-netdev` back ends (`user`, which is slirp, is optional at build time since
    /// QEMU 7.2).
    pub netdevs: Vec<String>,
    /// virtio-gpu-gl has the `venus` property (QEMU 9.2 and later, with virglrenderer 1.0).
    pub venus: bool,
}

/// How long one probe of QEMU may take before it is killed.
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

/// What [`probe_all`] found, and whether every probe ran to its end (only then is it cached).
struct Probed {
    version: String,
    features: QemuFeatures,
    complete: bool,
}

/// The commands that make QEMU print the values of BlockdevAioOptions in its QMP schema.
const QMP_SCHEMA: &[u8] = b"{\"execute\":\"qmp_capabilities\"}\n{\"execute\":\"query-qmp-schema\"}\n{\"execute\":\"quit\"}\n";

/// Runs every probe of `qemu` at once, each with [`PROBE_TIMEOUT`].
fn probe_all(qemu: &Path) -> Probed {
    // The 3D GPU the command line uses: virtio-vga-gl where there is VGA (x86), else
    // virtio-gpu-gl-pci. Distributions package the two as separate modules.
    let name = qemu.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let x86 = name.contains("x86_64") || (name == "qemu-kvm" && cfg!(target_arch = "x86_64"));
    let gl_device = if x86 { "virtio-vga-gl" } else { "virtio-gpu-gl-pci" };
    let gl_help = format!("{gl_device},help");
    let gl_probe = ["-device", gl_help.as_str()];
    let run = |args: &[&str], input: &[u8]| -> Option<std::process::Output> {
        let mut cmd = std::process::Command::new(qemu);
        // NO_AT_BRIDGE: GTK builds would otherwise try the accessibility bus for every help.
        cmd.args(args).env("LC_ALL", "C").env("NO_AT_BRIDGE", "1");
        match output_with_timeout(&mut cmd, input, PROBE_TIMEOUT) {
            Ok(out) => Some(out),
            Err(e) => {
                log::warn!("probing {} {}: {e}", qemu.display(), args.join(" "));
                None
            }
        }
    };
    // Help goes to standard output; some builds print it to standard error.
    let text = |out: &Option<std::process::Output>| {
        out.as_ref()
            .map(|o| if o.stdout.is_empty() { String::from_utf8_lossy(&o.stderr).into_owned() } else { String::from_utf8_lossy(&o.stdout).into_owned() })
            .unwrap_or_default()
    };
    let qmp = ["-machine", "none", "-nodefaults", "-display", "none", "-S", "-qmp", "stdio"];
    let results: Vec<Option<std::process::Output>> = std::thread::scope(|s| {
        let probes: [(&[&str], &[u8]); 8] = [
            (&["--version"], b""),
            (&["-device", "help"], b""),
            (&["-netdev", "help"], b""),
            (&["-audiodev", "help"], b""),
            (&["-display", "help"], b""),
            (&gl_probe, b""),
            // The help lists -sandbox even without seccomp; parsing it tells (-version exits
            // right after the options before it are parsed).
            (&["-sandbox", "on", "-version"], b""),
            (&qmp, QMP_SCHEMA),
        ];
        let handles: Vec<_> = probes.into_iter().map(|(args, input)| s.spawn(move || run(args, input))).collect();
        handles.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let complete = results.iter().all(Option::is_some);
    let [version, devices, netdevs, audio, displays, gl, sandbox, schema] = <[_; 8]>::try_from(results).unwrap_or_else(|_| unreachable!("eight probes"));
    let version = text(&version).lines().next().map(|l| l.trim().trim_start_matches("QEMU emulator version ").to_owned()).unwrap_or_default();
    let devices = text(&devices);
    let netdevs = parse_help_list(&text(&netdevs));
    let aio = parse_aio_modes(&schema.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default());
    let features = QemuFeatures {
        sandbox: sandbox.is_some_and(|o| o.status.success()),
        virgl: devices.contains(&format!("\"{gl_device}\"")),
        vfio_user: devices.contains("\"vfio-user-pci\""),
        virtio_sound: devices.contains("\"virtio-sound-pci\""),
        aio_io_uring: aio.iter().any(|m| m == "io_uring"),
        audio_drivers: parse_help_list(&text(&audio)),
        displays: parse_help_list(&text(&displays)),
        netdevs,
        venus: gl.is_some_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim_start().starts_with("venus="))),
    };
    Probed { version, features, complete }
}

/// The names of a QEMU help list: a heading that ends with a colon, then one name a line,
/// up to an empty line or the end.
fn parse_help_list(text: &str) -> Vec<String> {
    let mut lines = text.lines().skip_while(|l| !l.trim_end().ends_with(':'));
    lines.next();
    lines.map(str::trim).take_while(|l| !l.is_empty()).filter(|l| !l.contains(' ')).map(str::to_owned).collect()
}

/// The values of QAPI's BlockdevAioOptions in a QMP schema reply, which leaves out io_uring
/// when the build lacks it. The help output does not list them.
fn parse_aio_modes(replies: &str) -> Vec<String> {
    replies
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

/// Bumped whenever what is probed or how changes, so old caches are not read.
const CACHE_FORMAT: u32 = 3;

#[derive(Serialize, Deserialize)]
struct CacheFile {
    key: String,
    version: String,
    features: QemuFeatures,
}

fn mtime_ns(meta: &std::fs::Metadata) -> u128 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0)
}

/// The directories QEMU loads its modules (display, audio and device drivers that
/// distributions package separately) from: installing one changes what QEMU has without
/// touching the binary.
fn module_dirs(binary: &Path) -> Vec<PathBuf> {
    let triplet = format!("{}-linux-gnu", std::env::consts::ARCH);
    let mut prefixes: Vec<PathBuf> = binary.parent().and_then(Path::parent).map(Path::to_owned).into_iter().collect();
    prefixes.push("/usr".into());
    let mut dirs: Vec<PathBuf> = std::env::var_os("QEMU_MODULE_DIR").map(PathBuf::from).into_iter().collect();
    for prefix in prefixes {
        for sub in ["lib64/qemu".to_owned(), "lib/qemu".to_owned(), format!("lib/{triplet}/qemu")] {
            let dir = prefix.join(sub);
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

/// What identifies a QEMU build: the binary (path, size, times, inode) and its module
/// directories. `None` when the binary cannot be read.
fn cache_key(qemu: &Path) -> Option<String> {
    use std::fmt::Write;
    let real = std::fs::canonicalize(qemu).ok()?;
    let meta = std::fs::metadata(&real).ok()?;
    let mut key = format!("{CACHE_FORMAT} {}\n{}\n{} {}", env!("CARGO_PKG_VERSION"), real.display(), meta.len(), mtime_ns(&meta));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = write!(key, " {} {} {}.{}", meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec());
    }
    key.push('\n');
    for dir in module_dirs(&real) {
        if let Ok(m) = std::fs::metadata(&dir) {
            let _ = writeln!(key, "{} {}", dir.display(), mtime_ns(&m));
        }
    }
    if let Some(dir) = std::env::var_os("QEMU_MODULE_DIR") {
        let _ = writeln!(key, "QEMU_MODULE_DIR={}", Path::new(&dir).display());
    }
    Some(key)
}

/// FNV-1a, for the cache's file name (the file holds the whole key, which is compared).
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// `$XDG_CACHE_HOME/virtualcube`.
fn cache_dir() -> Option<PathBuf> {
    vcube_api::paths::cache_dir()
}

fn read_cache(path: &Path, key: &str) -> Option<(String, QemuFeatures)> {
    let text = std::fs::read_to_string(path).ok()?;
    let file: CacheFile = serde_json::from_str(&text).ok()?;
    (file.key == key).then_some((file.version, file.features))
}

fn write_cache(path: &Path, file: &CacheFile) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no directory"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("qemu"), std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(file).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// QEMU's version line and features, from the cache when it holds this build, else probed
/// (and cached when every probe finished).
fn probe_cached(qemu: &Path) -> (String, QemuFeatures) {
    let key = cache_key(qemu);
    let path = key.as_deref().zip(cache_dir()).map(|(key, dir)| dir.join(format!("qemu-{:016x}.json", fnv1a(key))));
    if let (Some(key), Some(path)) = (&key, &path)
        && let Some(hit) = read_cache(path, key)
    {
        return hit;
    }
    let probed = probe_all(qemu);
    if probed.complete
        && let (Some(key), Some(path)) = (key, path)
    {
        let file = CacheFile { key, version: probed.version, features: probed.features };
        if let Err(e) = write_cache(&path, &file) {
            log::debug!("cannot cache QEMU's features in {}: {e}", path.display());
        }
        return (file.version, file.features);
    }
    (probed.version, probed.features)
}

impl QemuFeatures {
    /// Runs `qemu` to find what it was built with: its probes run at once, and each is
    /// killed after 15 seconds (a feature whose probe did not finish counts as missing).
    pub fn probe(qemu: &Path) -> Self {
        probe_all(qemu).features
    }

    /// [`QemuFeatures::probe`], kept in `$XDG_CACHE_HOME/virtualcube` for as long as the
    /// QEMU binary and its module directories stay as they are.
    pub fn probe_cached(qemu: &Path) -> Self {
        probe_cached(qemu).1
    }

    /// Whether this QEMU has the `-display` back end `name`. An empty list (the probe failed)
    /// counts as having it, so a probe that breaks does not turn features off.
    pub fn has_display(&self, name: &str) -> bool {
        self.displays.is_empty() || self.displays.iter().any(|d| d == name)
    }

    /// Whether this QEMU has the `-netdev` back end `name`; an empty list (the probe failed)
    /// counts as having it.
    pub fn has_netdev(&self, name: &str) -> bool {
        self.netdevs.is_empty() || self.netdevs.iter().any(|d| d == name)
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

fn meminfo_kib(key: &str) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.trim().strip_suffix(" kB")?.parse().ok())
}

/// Whether `path` is a file this user may run.
pub fn executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Finds a program on `PATH` (its absolute directories only), or in the sbin directories
/// distributions keep daemons in.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .chain(["/usr/sbin", "/usr/libexec", "/usr/lib/qemu", "/usr/local/sbin", "/usr/bin", "/sbin"].map(PathBuf::from))
        .map(|dir| dir.join(name))
        .find(|p| executable(p))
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

    #[test]
    fn help_lists() {
        let displays = "Available display backend types:\nnone\ngtk\negl-headless\n\nSome display backends support suboptions, which can be set with\n   -display backend,option=value\n";
        assert_eq!(parse_help_list(displays), ["none", "gtk", "egl-headless"]);
        assert_eq!(parse_help_list("Available audio drivers:\nnone\npipewire\n"), ["none", "pipewire"]);
        assert!(parse_help_list("").is_empty());
        assert!(parse_help_list("qemu: error\n").is_empty());
    }

    #[test]
    fn aio_from_schema() {
        let reply = r#"{"return": {}}
{"return": [{"name": "1", "meta-type": "enum", "members": [{"name": "threads"}, {"name": "native"}, {"name": "io_uring"}]}, {"name": "2", "meta-type": "object"}]}"#;
        assert_eq!(parse_aio_modes(reply), ["threads", "native", "io_uring"]);
        assert!(parse_aio_modes("garbage").is_empty());
    }

    #[test]
    fn features_round_trip_and_old_caches() {
        let f = QemuFeatures { virgl: true, netdevs: vec!["user".into()], ..QemuFeatures::default() };
        let json = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<QemuFeatures>(&json).unwrap(), f);
        // A cache written before a field existed still reads.
        assert!(serde_json::from_str::<QemuFeatures>(r#"{"virgl": true}"#).unwrap().virgl);
        assert!(f.has_netdev("user") && !f.has_netdev("passt"));
        assert!(QemuFeatures::default().has_netdev("user"));
    }

    #[cfg(unix)]
    #[test]
    fn cache_key_follows_the_binary() {
        let dir = std::env::temp_dir().join(format!("vcube-qemu-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let bin = dir.join("bin/qemu-system-test");
        std::fs::write(&bin, "a").unwrap();
        let first = cache_key(&bin).unwrap();
        assert_eq!(cache_key(&bin).unwrap(), first);
        std::fs::write(&bin, "bb").unwrap();
        assert_ne!(cache_key(&bin).unwrap(), first);
        let second = cache_key(&bin).unwrap();
        // A module installed beside it changes the key too.
        std::fs::create_dir_all(dir.join("lib64/qemu")).unwrap();
        assert_ne!(cache_key(&bin).unwrap(), second);
        assert!(cache_key(&dir.join("missing")).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn cache_files() {
        let dir = std::env::temp_dir().join(format!("vcube-qemu-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("qemu-1.json");
        let file = CacheFile { key: "k".into(), version: "10.1.0".into(), features: QemuFeatures { vfio_user: true, ..Default::default() } };
        write_cache(&path, &file).unwrap();
        assert_eq!(read_cache(&path, "k"), Some(("10.1.0".into(), file.features.clone())));
        assert_eq!(read_cache(&path, "other"), None);
        std::fs::write(&path, "{").unwrap();
        assert_eq!(read_cache(&path, "k"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Probes the host's QEMU, cold and through the cache, and checks they agree.
    #[test]
    #[ignore = "runs the host's QEMU"]
    fn probe_host_qemu() {
        let Some(qemu) = qemu_candidates(Arch::host()).into_iter().next() else { return };
        let start = std::time::Instant::now();
        let cold = QemuFeatures::probe(&qemu);
        eprintln!("probe: {:?} in {:?}", cold, start.elapsed());
        let _ = QemuFeatures::probe_cached(&qemu);
        let start = std::time::Instant::now();
        let warm = QemuFeatures::probe_cached(&qemu);
        eprintln!("cached: {:?}", start.elapsed());
        assert_eq!(cold, warm);
        assert!(!cold.displays.is_empty());
    }
}
