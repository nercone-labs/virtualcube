//! What to install for a part the host lacks, on the user's distribution, and installing it.
//!
//! A machine starts without what the host lacks ([`crate::adapt`]); this module turns each
//! missing part into a fix the user can run with one click: packages through PackageKit (or
//! the distribution's own package manager through pkexec), or a group to join.

use std::path::Path;
use std::process::Command;
use vcube_api::protocol::Fix;

/// Distributions by the package names they use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Fedora,
    Debian,
    Arch,
    Suse,
    Unknown,
}

/// The distribution: its family and its name for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Distro {
    pub family: Family,
    pub name: String,
}

impl Distro {
    pub fn detect() -> Self {
        let text = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default();
        Self::parse(&text)
    }

    /// Reads `os-release(5)`.
    pub fn parse(text: &str) -> Self {
        let get = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_owned())
                .unwrap_or_default()
        };
        let ids = format!("{} {}", get("ID"), get("ID_LIKE"));
        let has = |id: &str| ids.split_whitespace().any(|w| w == id);
        let family = if has("fedora") || has("rhel") || has("centos") {
            Family::Fedora
        } else if has("debian") || has("ubuntu") {
            Family::Debian
        } else if has("arch") {
            Family::Arch
        } else if has("suse") || has("opensuse") || ids.contains("opensuse") {
            Family::Suse
        } else {
            Family::Unknown
        };
        let name = Some(get("PRETTY_NAME")).filter(|n| !n.is_empty()).unwrap_or_else(|| get("NAME"));
        Self { family, name }
    }
}

/// What a fix is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Qemu,
    QemuImg,
    Kvm,
    Graphics3d,
    RenderNode,
    Uefi,
    Tpm,
    Passt,
    Sound,
    QemuWindow,
    QemuNewer,
}

impl Need {
    pub fn id(self) -> &'static str {
        match self {
            Self::Qemu => "qemu",
            Self::QemuImg => "qemu-img",
            Self::Kvm => "kvm",
            Self::Graphics3d => "3d",
            Self::RenderNode => "render-node",
            Self::Uefi => "uefi",
            Self::Tpm => "tpm",
            Self::Passt => "network",
            Self::Sound => "sound",
            Self::QemuWindow => "qemu-window",
            Self::QemuNewer => "qemu-newer",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        [
            Self::Qemu,
            Self::QemuImg,
            Self::Kvm,
            Self::Graphics3d,
            Self::RenderNode,
            Self::Uefi,
            Self::Tpm,
            Self::Passt,
            Self::Sound,
            Self::QemuWindow,
            Self::QemuNewer,
        ]
        .into_iter()
        .find(|n| n.id() == id)
    }
}

/// The distribution's QEMU for this architecture, which the other packages extend.
fn qemu_package(family: Family) -> &'static [&'static str] {
    let arm = cfg!(target_arch = "aarch64");
    match (family, arm) {
        (Family::Fedora, false) => &["qemu-system-x86-core", "qemu-img"],
        (Family::Fedora, true) => &["qemu-system-aarch64-core", "qemu-img"],
        (Family::Debian, false) => &["qemu-system-x86", "qemu-utils"],
        (Family::Debian, true) => &["qemu-system-arm", "qemu-utils"],
        (Family::Arch, false) => &["qemu-system-x86", "qemu-img"],
        (Family::Arch, true) => &["qemu-system-aarch64", "qemu-img"],
        (Family::Suse, false) => &["qemu-x86", "qemu-tools"],
        (Family::Suse, true) => &["qemu-arm", "qemu-tools"],
        (Family::Unknown, _) => &[],
    }
}

/// The packages that give `need`, with the distribution's names. Empty when it is not a
/// matter of packages (or the distribution is unknown).
pub fn packages(need: Need, family: Family) -> Vec<&'static str> {
    use Family::*;
    let arm = cfg!(target_arch = "aarch64");
    let mut out: Vec<&'static str> = Vec::new();
    let with_qemu = matches!(need, Need::Graphics3d | Need::Sound | Need::QemuWindow | Need::Qemu | Need::QemuNewer);
    if with_qemu {
        out.extend(qemu_package(family));
    }
    let more: &[&str] = match (need, family) {
        (Need::Qemu | Need::QemuNewer, _) => &[],
        (Need::QemuImg, Fedora | Arch) => &["qemu-img"],
        (Need::QemuImg, Debian) => &["qemu-utils"],
        (Need::QemuImg, Suse) => &["qemu-tools"],
        (Need::Graphics3d, Fedora) => &[
            "virglrenderer",
            "qemu-device-display-virtio-gpu",
            "qemu-device-display-virtio-gpu-gl",
            "qemu-device-display-virtio-gpu-pci",
            "qemu-device-display-virtio-gpu-pci-gl",
            "qemu-device-display-virtio-vga",
            "qemu-device-display-virtio-vga-gl",
            "qemu-ui-egl-headless",
            "qemu-ui-opengl",
        ],
        (Need::Graphics3d, Debian) => &["qemu-system-modules-opengl", "libvirglrenderer1"],
        (Need::Graphics3d, Arch) => &[
            "virglrenderer",
            "qemu-hw-display-virtio-gpu",
            "qemu-hw-display-virtio-gpu-gl",
            "qemu-hw-display-virtio-gpu-pci",
            "qemu-hw-display-virtio-gpu-pci-gl",
            "qemu-hw-display-virtio-vga",
            "qemu-hw-display-virtio-vga-gl",
            "qemu-ui-egl-headless",
            "qemu-ui-opengl",
        ],
        (Need::Graphics3d, Suse) => {
            &["virglrenderer", "qemu-hw-display-virtio-gpu", "qemu-hw-display-virtio-gpu-pci", "qemu-hw-display-virtio-vga", "qemu-ui-opengl"]
        }
        (Need::Uefi, Fedora) if arm => &["edk2-aarch64"],
        (Need::Uefi, Fedora) => &["edk2-ovmf"],
        (Need::Uefi, Debian) if arm => &["qemu-efi-aarch64"],
        (Need::Uefi, Debian) => &["ovmf"],
        (Need::Uefi, Arch) if arm => &["edk2-aarch64"],
        (Need::Uefi, Arch) => &["edk2-ovmf"],
        (Need::Uefi, Suse) if arm => &["qemu-uefi-aarch64"],
        (Need::Uefi, Suse) => &["qemu-ovmf-x86_64"],
        (Need::Tpm, Debian) => &["swtpm", "swtpm-tools"],
        (Need::Tpm, Fedora | Arch | Suse) => &["swtpm"],
        (Need::Passt, Fedora | Debian | Arch | Suse) => &["passt"],
        (Need::Sound, Fedora) => &["qemu-audio-pipewire", "qemu-audio-pa"],
        (Need::Sound, Arch) => &["qemu-audio-pipewire", "qemu-audio-pa"],
        (Need::Sound, Suse) => &["qemu-audio-pipewire", "qemu-audio-pa"],
        (Need::Sound, Debian) => &[],
        (Need::QemuWindow, Fedora | Arch | Suse) => &["qemu-ui-gtk"],
        (Need::QemuWindow, Debian) => &["qemu-system-gui"],
        _ => &[],
    };
    out.extend(more);
    if family == Unknown {
        out.clear();
    }
    out
}

/// The program fixes install packages with, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installer {
    /// PackageKit's `pkcon`, which asks for authorization through the desktop.
    PackageKit,
    /// The distribution's package manager, through pkexec.
    Native(&'static str),
}

impl Installer {
    pub fn detect(family: Family) -> Option<Self> {
        if crate::host::find_program("pkcon").is_some() {
            return Some(Self::PackageKit);
        }
        let native = match family {
            Family::Fedora => "dnf",
            Family::Debian => "apt-get",
            Family::Arch => "pacman",
            Family::Suse => "zypper",
            Family::Unknown => return None,
        };
        (crate::host::find_program(native).is_some() && crate::host::find_program("pkexec").is_some()).then_some(Self::Native(native))
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::PackageKit => "PackageKit",
            Self::Native(n) => n,
        }
    }

    /// The command that installs `packages`.
    pub fn command(&self, packages: &[&str]) -> Vec<String> {
        let mut cmd: Vec<String> = match self {
            Self::PackageKit => vec!["pkcon".into(), "-y".into(), "-p".into(), "install".into()],
            Self::Native("dnf") => vec!["pkexec".into(), "dnf".into(), "install".into(), "-y".into()],
            Self::Native("apt-get") => vec!["pkexec".into(), "apt-get".into(), "install".into(), "-y".into()],
            Self::Native("pacman") => vec!["pkexec".into(), "pacman".into(), "-S".into(), "--needed".into(), "--noconfirm".into()],
            Self::Native("zypper") => vec!["pkexec".into(), "zypper".into(), "--non-interactive".into(), "install".into()],
            Self::Native(other) => vec!["pkexec".into(), (*other).into(), "install".into()],
        };
        cmd.extend(packages.iter().map(|p| (*p).to_owned()));
        cmd
    }
}

/// The command a person would type for `packages`.
fn manual_command(family: Family, packages: &[&str]) -> String {
    let list = packages.join(" ");
    match family {
        Family::Fedora => format!("sudo dnf install {list}"),
        Family::Debian => format!("sudo apt install {list}"),
        Family::Arch => format!("sudo pacman -S --needed {list}"),
        Family::Suse => format!("sudo zypper install {list}"),
        Family::Unknown => format!("install {list}"),
    }
}

fn user_name() -> String {
    std::env::var("USER").ok().filter(|u| !u.is_empty() && u.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))).unwrap_or_else(|| {
        // SAFETY: getpwuid's result is read at once, before another call can reuse it.
        unsafe {
            let pw = libc::getpwuid(libc::getuid());
            if pw.is_null() { String::new() } else { std::ffi::CStr::from_ptr((*pw).pw_name).to_string_lossy().into_owned() }
        }
    })
}

/// The group that owns `path`, when it exists.
fn group_of(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let gid = std::fs::metadata(path).ok()?.gid();
    // SAFETY: getgrgid's result is read at once.
    unsafe {
        let gr = libc::getgrgid(gid);
        if gr.is_null() { None } else { Some(std::ffi::CStr::from_ptr((*gr).gr_name).to_string_lossy().into_owned()) }
    }
}

/// The fix for `need` on this host, or `None` when there is nothing to install or do.
pub fn fix(need: Need, distro: &Distro, installer: Option<&Installer>) -> Option<Fix> {
    let id = need.id().to_owned();
    match need {
        Need::Kvm | Need::RenderNode => {
            let path = if need == Need::Kvm { Path::new("/dev/kvm") } else { Path::new("/dev/dri/renderD128") };
            let group = group_of(path).unwrap_or_else(|| if need == Need::Kvm { "kvm".into() } else { "render".into() });
            if group == "root" {
                return None;
            }
            let user = user_name();
            Some(Fix {
                id,
                description: format!("Add {user} to the {group} group, so VirtualCUBE can use {}. Takes effect at the next login.", path.display()),
                packages: Vec::new(),
                command: format!("sudo usermod -aG {group} {user}"),
                automatic: !user.is_empty() && crate::host::find_program("pkexec").is_some(),
                relogin: true,
            })
        }
        Need::QemuNewer => {
            let packages = packages(need, distro.family);
            Some(Fix {
                id,
                description: "Update QEMU to 10.1 or later (the CUBE device needs its vfio-user client).".into(),
                command: if packages.is_empty() { "update QEMU".into() } else { manual_command(distro.family, &packages) },
                automatic: installer.is_some() && !packages.is_empty(),
                packages: packages.iter().map(|p| (*p).to_owned()).collect(),
                relogin: false,
            })
        }
        _ => {
            let packages = packages(need, distro.family);
            if packages.is_empty() {
                return None;
            }
            let what = match need {
                Need::Qemu => "QEMU",
                Need::QemuImg => "qemu-img, for disk images",
                Need::Graphics3d => "3D graphics for the guest (virglrenderer and QEMU's OpenGL parts)",
                Need::Uefi => "UEFI firmware",
                Need::Tpm => "an emulated TPM (Windows 11 needs it)",
                Need::Passt => "user-mode networking (passt)",
                Need::Sound => "QEMU's sound drivers for PipeWire and PulseAudio",
                Need::QemuWindow => "QEMU's own window (GTK)",
                _ => "it",
            };
            Some(Fix {
                id,
                description: format!("Install {what}."),
                command: manual_command(distro.family, &packages),
                automatic: installer.is_some(),
                packages: packages.iter().map(|p| (*p).to_owned()).collect(),
                relogin: false,
            })
        }
    }
}

/// Runs `fix`, asking the user for authorization through the desktop. Returns what the
/// command printed.
pub fn run(fix: &Fix, installer: Option<&Installer>) -> Result<String, String> {
    let cmd: Vec<String> = if fix.packages.is_empty() {
        // Joining a group.
        let mut parts = fix.command.split_whitespace().skip(1).map(str::to_owned).collect::<Vec<_>>();
        if parts.first().map(String::as_str) != Some("usermod") {
            return Err(format!("run this yourself: {}", fix.command));
        }
        parts.insert(0, "pkexec".into());
        parts
    } else {
        let installer = installer.ok_or_else(|| format!("no package manager VirtualCUBE can use: run {}", fix.command))?;
        let packages: Vec<&str> = fix.packages.iter().map(String::as_str).collect();
        installer.command(&packages)
    };
    log::info!("fix {}: {}", fix.id, cmd.join(" "));
    let out = Command::new(&cmd[0]).args(&cmd[1..]).env("LC_ALL", "C").stdin(std::process::Stdio::null()).output().map_err(|e| format!("{}: {e}", cmd[0]))?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    match out.status.code() {
        Some(0) => Ok(text),
        // pkexec: dismissed or not authorized.
        Some(126) | Some(127) if cmd[0] == "pkexec" => Err("authorization was refused".into()),
        // PackageKit says this when every package is already installed.
        Some(4) if matches!(installer, Some(Installer::PackageKit)) && text.contains("already installed") => Ok(text),
        _ => Err(text.trim().lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release() {
        let f = Distro::parse("NAME=\"Fedora Linux\"\nID=fedora\nPRETTY_NAME=\"Fedora Linux 45\"\n");
        assert_eq!(f, Distro { family: Family::Fedora, name: "Fedora Linux 45".into() });
        assert_eq!(Distro::parse("ID=ubuntu\nID_LIKE=debian\n").family, Family::Debian);
        assert_eq!(Distro::parse("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n").family, Family::Suse);
        assert_eq!(Distro::parse("ID=endeavouros\nID_LIKE=arch\n").family, Family::Arch);
        assert_eq!(Distro::parse("ID=nixos\n").family, Family::Unknown);
    }

    #[test]
    fn three_d_on_fedora_includes_qemu_and_virgl() {
        let p = packages(Need::Graphics3d, Family::Fedora);
        assert!(p.contains(&"virglrenderer") && p.contains(&"qemu-ui-egl-headless"));
        assert!(p.iter().any(|p| p.starts_with("qemu-system-")));
        assert!(packages(Need::Tpm, Family::Unknown).is_empty());
        let distro = Distro { family: Family::Fedora, name: "Fedora".into() };
        let f = fix(Need::Graphics3d, &distro, Some(&Installer::PackageKit)).unwrap();
        assert!(f.automatic && f.command.starts_with("sudo dnf install "));
        assert_eq!(Installer::PackageKit.command(&["a"]), ["pkcon", "-y", "-p", "install", "a"]);
        assert_eq!(Need::from_id("3d"), Some(Need::Graphics3d));
    }
}
