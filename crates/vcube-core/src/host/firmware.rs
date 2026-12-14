//! UEFI firmware, found through QEMU's firmware descriptors (`docs/interop/firmware.json`),
//! which every distribution installs, so no path is hard-coded.

use super::Arch;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// A UEFI firmware build for the machine VirtualCUBE uses on this architecture (q35 on
/// x86-64, virt on AArch64), with its variable store template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UefiFirmware {
    pub description: String,
    pub code: PathBuf,
    pub code_format: String,
    pub vars_template: PathBuf,
    pub vars_format: String,
    pub secure_boot: bool,
    /// Microsoft's keys are enrolled, so Secure Boot is on from the first boot.
    pub enrolled_keys: bool,
    /// The firmware needs System Management Mode (every Secure Boot build does).
    pub requires_smm: bool,
}

#[derive(Deserialize)]
struct Descriptor {
    #[serde(default)]
    description: String,
    #[serde(rename = "interface-types")]
    interface_types: Vec<String>,
    mapping: Mapping,
    targets: Vec<Target>,
    #[serde(default)]
    features: Vec<String>,
}

#[derive(Deserialize)]
struct Mapping {
    device: String,
    #[serde(default)]
    mode: Option<String>,
    executable: Option<FileRef>,
    #[serde(rename = "nvram-template")]
    nvram_template: Option<FileRef>,
}

#[derive(Deserialize)]
struct FileRef {
    filename: PathBuf,
    format: String,
}

#[derive(Deserialize)]
struct Target {
    architecture: String,
    machines: Vec<String>,
}

/// The machine type prefix firmware must support on `arch`.
fn machine_prefix(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "pc-q35",
        Arch::Aarch64 => "virt",
    }
}

/// Parses one descriptor; `None` for one that is not split-flash UEFI for `arch`'s machine,
/// or that needs a confidential-computing platform.
pub fn parse_descriptor(text: &str, arch: Arch) -> Option<UefiFirmware> {
    let d: Descriptor = serde_json::from_str(text).ok()?;
    if !d.interface_types.iter().any(|t| t == "uefi") || d.mapping.device != "flash" || d.mapping.mode.as_deref().unwrap_or("split") != "split" {
        return None;
    }
    let machine = machine_prefix(arch);
    let supported = d.targets.iter().any(|t| t.architecture == arch.name() && t.machines.iter().any(|m| m.starts_with(machine)));
    let special = d.features.iter().any(|f| matches!(f.as_str(), "amd-sev-snp" | "intel-tdx" | "verbose-static")) && !d.features.iter().any(|f| f == "acpi-s3");
    if !supported || special {
        return None;
    }
    let code = d.mapping.executable?;
    let vars = d.mapping.nvram_template?;
    let has = |f: &str| d.features.iter().any(|x| x == f);
    Some(UefiFirmware {
        description: d.description,
        code: code.filename,
        code_format: code.format,
        vars_template: vars.filename,
        vars_format: vars.format,
        secure_boot: has("secure-boot"),
        enrolled_keys: has("enrolled-keys"),
        requires_smm: has("requires-smm"),
    })
}

/// The directories QEMU reads descriptors from, in its order of precedence, plus those of
/// a QEMU installed elsewhere (`qemu_prefix/share/qemu/firmware`).
pub fn descriptor_dirs(qemu_binary: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(config) = dirs::config_dir() {
        dirs.push(config.join("qemu/firmware"));
    }
    dirs.push("/etc/qemu/firmware".into());
    dirs.push("/usr/share/qemu/firmware".into());
    if let Some(prefix) = qemu_binary.and_then(|b| std::fs::canonicalize(b).ok()).and_then(|b| Some(b.parent()?.parent()?.to_owned())) {
        dirs.push(prefix.join("share/qemu/firmware"));
    }
    dirs
}

/// Every usable firmware for `arch`, in file-name order (lower numbers are preferred, as in QEMU).
pub fn list(dirs: &[PathBuf], arch: Arch) -> Vec<UefiFirmware> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // A file of the same name in an earlier directory overrides later ones.
            if name.ends_with(".json") && !files.iter().any(|(n, _)| *n == name) {
                files.push((name, e.path()));
            }
        }
    }
    files.sort();
    files
        .iter()
        .filter_map(|(_, p)| parse_descriptor(&std::fs::read_to_string(p).ok()?, arch))
        .filter(|f| f.code.is_file() && f.vars_template.is_file())
        .collect()
}

/// The firmware to boot with: with Secure Boot, one with Microsoft's keys enrolled if any,
/// else any Secure Boot build. Without, one without Secure Boot; where only Secure Boot
/// builds are installed, one without enrolled keys (which enforces nothing), else any.
pub fn choose(firmwares: &[UefiFirmware], secure_boot: bool) -> Option<&UefiFirmware> {
    let find = |want: fn(&UefiFirmware) -> bool| firmwares.iter().find(|f| want(f));
    if secure_boot {
        find(|f| f.secure_boot && f.enrolled_keys).or_else(|| find(|f| f.secure_boot))
    } else {
        find(|f| !f.secure_boot).or_else(|| find(|f| !f.enrolled_keys)).or_else(|| firmwares.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SB: &str = r#"{"description":"OVMF SB","interface-types":["uefi"],
        "mapping":{"device":"flash","mode":"split",
          "executable":{"filename":"/fw/code.sb.fd","format":"raw"},
          "nvram-template":{"filename":"/fw/vars.sb.fd","format":"raw"}},
        "targets":[{"architecture":"x86_64","machines":["pc-q35-*"]}],
        "features":["acpi-s3","enrolled-keys","requires-smm","secure-boot"],"tags":[]}"#;

    #[test]
    fn parses() {
        let f = parse_descriptor(SB, Arch::X86_64).unwrap();
        assert!(f.secure_boot && f.enrolled_keys && f.requires_smm);
        assert_eq!(f.code, PathBuf::from("/fw/code.sb.fd"));
        let arm = SB.replace("x86_64", "aarch64");
        assert!(parse_descriptor(&arm, Arch::X86_64).is_none());
        // AArch64 firmware is for the virt machine, not q35.
        assert!(parse_descriptor(&arm, Arch::Aarch64).is_none());
        let arm_virt = arm.replace("pc-q35-*", "virt-*").replace("\"requires-smm\",", "");
        let arm_fw = parse_descriptor(&arm_virt, Arch::Aarch64).unwrap();
        assert!(!arm_fw.requires_smm);
        assert!(parse_descriptor(&arm_virt, Arch::X86_64).is_none());
        let memory = SB.replace("\"flash\"", "\"memory\"");
        assert!(parse_descriptor(&memory, Arch::X86_64).is_none());
        let plain = SB.replace("\"enrolled-keys\",", "").replace("\"secure-boot\"", "\"verbose-dynamic\"");
        let plain = parse_descriptor(&plain, Arch::X86_64).unwrap();
        let both = [plain.clone(), f.clone()];
        assert_eq!(choose(&both, true), Some(&f));
        assert_eq!(choose(&both, false), Some(&plain));
    }
}
