//! PCI devices of the host, from sysfs, and what passing them through needs.

use super::{read_hex, read_trim};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// `domain:bus:device.function`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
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
            [d, b, df] => (u16::from_str_radix(d, 16).ok()?, *b, *df),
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

/// A PCI device of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PciDevice {
    pub address: PciAddress,
    pub vendor: u16,
    pub device: u16,
    /// Class, subclass and programming interface.
    pub class: u32,
    /// The bound driver (`nvidia`, `amdgpu`, `vfio-pci`), if any.
    pub driver: Option<String>,
    /// The IOMMU group; every device in a group goes to the guest together.
    pub iommu_group: Option<u32>,
    /// Virtual functions this physical function can create (SR-IOV), when it can.
    pub sriov_total_vfs: Option<u32>,
    /// The physical function of a virtual function.
    pub physfn: Option<PciAddress>,
    /// Vendor and device names from the PCI ID database.
    pub vendor_name: String,
    pub device_name: String,
}

impl PciDevice {
    /// A display controller (class 0x03).
    pub fn is_gpu(&self) -> bool {
        self.class >> 16 == 0x03
    }

    /// Part of the same card as a GPU: its HDMI audio, USB-C controller and the like, which
    /// share its slot and usually its IOMMU group.
    pub fn is_bridge(&self) -> bool {
        self.class >> 16 == 0x06
    }

    pub fn bound_to_vfio(&self) -> bool {
        self.driver.as_deref() == Some("vfio-pci")
    }

    pub fn display_name(&self) -> String {
        let vendor = if self.vendor_name.is_empty() { format!("{:04x}", self.vendor) } else { self.vendor_name.clone() };
        let device = if self.device_name.is_empty() { format!("{:04x}", self.device) } else { self.device_name.clone() };
        format!("{vendor} {device}")
    }
}

/// Every PCI device under `root` (`/sys/bus/pci/devices`).
pub fn list_in(root: &Path, ids: &PciIds) -> Vec<PciDevice> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out: Vec<PciDevice> = entries
        .flatten()
        .filter_map(|entry| {
            let address = PciAddress::parse(entry.file_name().to_str()?)?;
            let dir = entry.path();
            let vendor = read_hex(&dir.join("vendor"))? as u16;
            let device = read_hex(&dir.join("device"))? as u16;
            let class = read_hex(&dir.join("class"))? as u32;
            let link_name = |name: &str| std::fs::read_link(dir.join(name)).ok().and_then(|p| p.file_name()?.to_str().map(str::to_owned));
            Some(PciDevice {
                address,
                vendor,
                device,
                class,
                driver: link_name("driver"),
                iommu_group: link_name("iommu_group").and_then(|g| g.parse().ok()),
                sriov_total_vfs: read_trim(&dir.join("sriov_totalvfs")).and_then(|v| v.parse().ok()).filter(|&n| n > 0),
                physfn: link_name("physfn").and_then(|p| PciAddress::parse(&p)),
                vendor_name: ids.vendor(vendor).unwrap_or_default().to_owned(),
                device_name: ids.device(vendor, device).unwrap_or_default().to_owned(),
            })
        })
        .collect();
    out.sort_by_key(|d| d.address);
    out
}

/// Every PCI device of the host. The ID database is read once per process.
pub fn list() -> Vec<PciDevice> {
    static IDS: std::sync::OnceLock<PciIds> = std::sync::OnceLock::new();
    list_in(Path::new("/sys/bus/pci/devices"), IDS.get_or_init(PciIds::load))
}

/// The devices of an IOMMU group: passing one through passes them all.
pub fn group_members(devices: &[PciDevice], group: u32) -> Vec<&PciDevice> {
    devices.iter().filter(|d| d.iommu_group == Some(group)).collect()
}

/// Why a device cannot be passed through as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PassthroughProblem {
    /// The IOMMU is off (no groups): enable it in the firmware and with `intel_iommu=on` or
    /// `amd_iommu=on`.
    NoIommu,
    /// Not bound to vfio-pci yet; VirtualCUBE's helper binds it when the VM starts.
    NotBound { driver: Option<String> },
    /// Shares its IOMMU group with a device that is neither passed through nor a bridge.
    SharedGroup { with: PciAddress },
    /// The group's device node is not accessible to the user.
    NoAccess { node: PathBuf },
}

/// What stands between `address` and the guest, given the devices to pass through together.
pub fn check_passthrough(devices: &[PciDevice], address: PciAddress, together: &[PciAddress]) -> Vec<PassthroughProblem> {
    let Some(dev) = devices.iter().find(|d| d.address == address) else { return vec![PassthroughProblem::NoIommu] };
    let Some(group) = dev.iommu_group else { return vec![PassthroughProblem::NoIommu] };
    let mut problems = Vec::new();
    if !dev.bound_to_vfio() {
        problems.push(PassthroughProblem::NotBound { driver: dev.driver.clone() });
    }
    for other in group_members(devices, group) {
        if other.address != address && !together.contains(&other.address) && !other.is_bridge() {
            problems.push(PassthroughProblem::SharedGroup { with: other.address });
        }
    }
    let node = PathBuf::from(format!("/dev/vfio/{group}"));
    if dev.bound_to_vfio() && !super::accessible(&node) {
        problems.push(PassthroughProblem::NoAccess { node });
    }
    problems
}

/// The PCI ID database (`pci.ids`), for names.
#[derive(Default)]
pub struct PciIds {
    vendors: HashMap<u16, String>,
    devices: HashMap<(u16, u16), String>,
}

impl PciIds {
    /// Reads the database from where distributions keep it, or an empty one (names then
    /// show as IDs). A name that is not UTF-8 is read lossily rather than losing them all.
    pub fn load() -> Self {
        ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids", "/usr/local/share/hwdata/pci.ids", "/usr/local/share/pci.ids"]
            .iter()
            .find_map(|p| std::fs::read(p).ok())
            .map(|bytes| Self::parse(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default()
    }

    pub fn parse(text: &str) -> Self {
        let mut ids = Self::default();
        let mut vendor = None;
        for line in text.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            // The class section at the end uses another format.
            if line.starts_with("C ") {
                break;
            }
            if let Some(rest) = line.strip_prefix('\t') {
                if rest.starts_with('\t') {
                    continue; // subsystem
                }
                if let (Some(v), Some((id, name))) = (vendor, rest.split_once("  "))
                    && let Ok(id) = u16::from_str_radix(id, 16)
                {
                    ids.devices.insert((v, id), name.to_owned());
                }
            } else if let Some((id, name)) = line.split_once("  ") {
                vendor = u16::from_str_radix(id, 16).ok();
                if let Some(v) = vendor {
                    ids.vendors.insert(v, name.to_owned());
                }
            }
        }
        ids
    }

    pub fn vendor(&self, vendor: u16) -> Option<&str> {
        self.vendors.get(&vendor).map(String::as_str)
    }

    pub fn device(&self, vendor: u16, device: u16) -> Option<&str> {
        self.devices.get(&(vendor, device)).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::fs;

    #[test]
    fn addresses() {
        let a = PciAddress::parse("0000:01:00.1").unwrap();
        assert_eq!(a, PciAddress { domain: 0, bus: 1, device: 0, function: 1 });
        assert_eq!(a.to_string(), "0000:01:00.1");
        assert_eq!(PciAddress::parse("0a:1f.7").unwrap().to_string(), "0000:0a:1f.7");
        assert!(PciAddress::parse("00:20.0").is_none());
        assert!(PciAddress::parse("00:00.8").is_none());
        assert!(PciAddress::parse("garbage").is_none());
    }

    #[test]
    fn ids() {
        let ids = PciIds::parse("# c\n10de  NVIDIA Corporation\n\t2684  AD102 [GeForce RTX 4090]\n\t\t10de 167c  sub\nC 00  Unclassified\n");
        assert_eq!(ids.vendor(0x10de), Some("NVIDIA Corporation"));
        assert_eq!(ids.device(0x10de, 0x2684), Some("AD102 [GeForce RTX 4090]"));
    }

    #[cfg(unix)]
    fn fake_device(root: &Path, addr: &str, class: &str, driver: &str, group: &str) {
        let dir = root.join("devices").join(addr);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("vendor"), "0x10de\n").unwrap();
        fs::write(dir.join("device"), "0x2684\n").unwrap();
        fs::write(dir.join("class"), format!("{class}\n")).unwrap();
        let drv = root.join("drivers").join(driver);
        fs::create_dir_all(&drv).unwrap();
        std::os::unix::fs::symlink(&drv, dir.join("driver")).unwrap();
        let grp = root.join("groups").join(group);
        fs::create_dir_all(&grp).unwrap();
        std::os::unix::fs::symlink(&grp, dir.join("iommu_group")).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn sysfs_and_checks() {
        let root = std::env::temp_dir().join(format!("vcube-pci-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fake_device(&root, "0000:01:00.0", "0x030000", "vfio-pci", "14");
        fake_device(&root, "0000:01:00.1", "0x040300", "snd_hda_intel", "14");
        fake_device(&root, "0000:00:01.0", "0x060400", "pcieport", "14");
        let devices = list_in(&root.join("devices"), &PciIds::default());
        assert_eq!(devices.len(), 3);
        let gpu = PciAddress::parse("0000:01:00.0").unwrap();
        let audio = PciAddress::parse("0000:01:00.1").unwrap();
        assert!(devices.iter().find(|d| d.address == gpu).unwrap().is_gpu());
        let problems = check_passthrough(&devices, gpu, &[gpu]);
        assert!(problems.contains(&PassthroughProblem::SharedGroup { with: audio }));
        let problems = check_passthrough(&devices, gpu, &[gpu, audio]);
        assert!(!problems.iter().any(|p| matches!(p, PassthroughProblem::SharedGroup { .. })));
        let problems = check_passthrough(&devices, audio, &[gpu, audio]);
        assert!(problems.contains(&PassthroughProblem::NotBound { driver: Some("snd_hda_intel".into()) }));
        fs::remove_dir_all(&root).unwrap();
    }
}
