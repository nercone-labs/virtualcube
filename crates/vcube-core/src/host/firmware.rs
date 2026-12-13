//! UEFI firmware, found through QEMU's firmware descriptors (`docs/interop/firmware.json`),
//! which every distribution installs, so no path is hard-coded.

use serde::Deserialize;
use std::path::{Path, PathBuf};

/// A UEFI firmware build for the q35 machine, with its variable store template.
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

/// Parses one descriptor; `None` for one that is not split-flash UEFI for x86-64 q35, or
/// that needs a confidential-computing platform.
pub fn parse_descriptor(text: &str) -> Option<UefiFirmware> {
    let d: Descriptor = serde_json::from_str(text).ok()?;
    if !d.interface_types.iter().any(|t| t == "uefi") || d.mapping.device != "flash" || d.mapping.mode.as_deref().unwrap_or("split") != "split" {
        return None;
    }
    let q35 = d.targets.iter().any(|t| t.architecture == "x86_64" && t.machines.iter().any(|m| m.starts_with("pc-q35")));
    let special = d.features.iter().any(|f| matches!(f.as_str(), "amd-sev-snp" | "intel-tdx" | "verbose-static")) && !d.features.iter().any(|f| f == "acpi-s3");
    if !q35 || special {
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

/// Every usable firmware, in file-name order (lower numbers are preferred, as in QEMU).
pub fn list(dirs: &[PathBuf]) -> Vec<UefiFirmware> {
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
    files.iter().filter_map(|(_, p)| parse_descriptor(&std::fs::read_to_string(p).ok()?)).filter(|f| f.code.is_file() && f.vars_template.is_file()).collect()
}

/// The firmware to boot with: with Secure Boot, one with Microsoft's keys enrolled if any,
/// else any Secure Boot build; without, one without Secure Boot.
pub fn choose(firmwares: &[UefiFirmware], secure_boot: bool) -> Option<&UefiFirmware> {
    if secure_boot {
        firmwares.iter().find(|f| f.secure_boot && f.enrolled_keys).or_else(|| firmwares.iter().find(|f| f.secure_boot))
    } else {
        firmwares.iter().find(|f| !f.secure_boot)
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
        let f = parse_descriptor(SB).unwrap();
        assert!(f.secure_boot && f.enrolled_keys && f.requires_smm);
        assert_eq!(f.code, PathBuf::from("/fw/code.sb.fd"));
        let arm = SB.replace("x86_64", "aarch64");
        assert!(parse_descriptor(&arm).is_none());
        let memory = SB.replace("\"flash\"", "\"memory\"");
        assert!(parse_descriptor(&memory).is_none());
        let plain = SB.replace("\"enrolled-keys\",", "").replace("\"secure-boot\"", "\"verbose-dynamic\"");
        let plain = parse_descriptor(&plain).unwrap();
        let both = [plain.clone(), f.clone()];
        assert_eq!(choose(&both, true), Some(&f));
        assert_eq!(choose(&both, false), Some(&plain));
    }
}
