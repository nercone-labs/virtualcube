//! The privileged helper (`vcube-helper`), run through pkexec for the few things that need
//! root: binding PCI devices to vfio-pci, reserving huge pages, creating tap devices.

use std::path::PathBuf;
use std::process::Command;
use vcube_core::host::pci::{self, PassthroughProblem, PciAddress};

/// Where the helper is: beside this executable (a build tree), in `../libexec/virtualcube`
/// from it (an installation under any prefix; the polkit policy names that path), or where
/// packages install it.
pub fn helper_path() -> Option<PathBuf> {
    // Without `..`: pkexec matches the path against the policy's as written.
    let bin = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_owned()));
    let near =
        bin.iter().flat_map(|bin| [Some(bin.join("vcube-helper")), bin.parent().map(|prefix| prefix.join("libexec/virtualcube/vcube-helper"))]).flatten();
    near.chain(["/usr/libexec/virtualcube/vcube-helper".into(), "/usr/local/libexec/virtualcube/vcube-helper".into()]).find(|p| p.is_file())
}

/// Runs the helper with `args` as root, asking for authorization.
pub fn run(args: &[&str]) -> Result<(), String> {
    let helper = helper_path().ok_or("vcube-helper is not installed")?;
    let out = Command::new("pkexec").arg(&helper).args(args).output().map_err(|e| format!("pkexec: {e}"))?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126) | Some(127) => Err("authorization was refused".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()),
    }
}

/// Makes sure every device of `addresses` is bound to vfio-pci and its group open to this
/// user, running the helper when one is not.
pub fn ensure_vfio(addresses: &[String]) -> Result<(), String> {
    let parsed: Vec<PciAddress> = addresses.iter().map(|a| PciAddress::parse(a).ok_or(format!("{a} is not a PCI address"))).collect::<Result<_, _>>()?;
    let devices = pci::list();
    let mut need = Vec::new();
    for &addr in &parsed {
        for problem in pci::check_passthrough(&devices, addr, &parsed) {
            match problem {
                PassthroughProblem::NotBound { .. } | PassthroughProblem::NoAccess { .. } => need.push(addr.to_string()),
                PassthroughProblem::SharedGroup { with } => {
                    return Err(format!("{addr} shares its IOMMU group with {with}, which must be passed through too (or the group split with ACS)"));
                }
                PassthroughProblem::NoIommu => return Err(format!("{addr} has no IOMMU group")),
            }
        }
    }
    need.dedup();
    if need.is_empty() {
        return Ok(());
    }
    let mut args = vec!["vfio-bind"];
    args.extend(need.iter().map(String::as_str));
    run(&args)
}

/// Gives the devices back to their host drivers.
pub fn release_vfio(addresses: &[String]) -> Result<(), String> {
    let mut args = vec!["vfio-unbind"];
    args.extend(addresses.iter().map(String::as_str));
    run(&args)
}
