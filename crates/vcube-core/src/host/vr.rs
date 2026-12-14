//! VR hardware of the host: headsets, their controllers and tracking, on USB, and the
//! display connectors a headset is plugged into.
//!
//! A PC VR headset is two devices: its sensors, cameras and audio on USB, and its panels on
//! a GPU's DisplayPort or HDMI output. A guest that runs a VR runtime (SteamVR, the Oculus
//! app, Windows Mixed Reality) needs both: the USB devices passed through, and the GPU whose
//! output the headset is on. This module finds them so the interface can offer exactly that.

use super::read_trim;
use super::usb::UsbDevice;
use std::path::{Path, PathBuf};

/// What a VR USB device is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrRole {
    Headset,
    Controller,
    /// Base stations' radio, or a tracking dongle.
    Tracking,
}

/// A USB device recognised as VR hardware.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VrUsbDevice {
    pub device: UsbDevice,
    pub role: VrRole,
    /// What it is, as far as its IDs tell.
    pub label: &'static str,
}

/// Recognises VR hardware by vendor and product ID. Vendors that make nothing but VR
/// hardware count whole; for the others only known products do.
pub fn classify_usb(vendor: u16, product: u16) -> Option<(VrRole, &'static str)> {
    use VrRole::*;
    Some(match (vendor, product) {
        // Valve: 0x2xxx are the Index, its controllers and Lighthouse receivers (also in
        // HTC's headsets); the rest are Steam Controllers and the Steam Deck.
        (0x28de, 0x2000) => (Tracking, "Valve Lighthouse receiver"),
        (0x28de, 0x2101) => (Tracking, "Valve Watchman dongle"),
        (0x28de, 0x2102) => (Controller, "Valve Index controller"),
        (0x28de, 0x2300) => (Headset, "Valve Index"),
        (0x28de, 0x2000..=0x2fff) => (Headset, "Valve VR device"),
        // HTC Vive family.
        (0x0bb4, 0x2c87) => (Headset, "HTC Vive"),
        (0x0bb4, 0x0306 | 0x0309 | 0x030e) => (Headset, "HTC Vive Pro"),
        // Oculus / Meta: Rift, Rift S, and Quest over Link.
        (0x2833, _) => (Headset, "Meta / Oculus headset"),
        // Windows Mixed Reality headsets' sensor hub.
        (0x045e, 0x0659) => (Headset, "Windows Mixed Reality headset"),
        // Bigscreen Beyond.
        (0x35bd, _) => (Headset, "Bigscreen Beyond"),
        // PlayStation VR.
        (0x054c, 0x09af) => (Headset, "PlayStation VR"),
        _ => return None,
    })
}

/// The VR devices among `devices`.
pub fn usb_devices(devices: &[UsbDevice]) -> Vec<VrUsbDevice> {
    devices.iter().filter_map(|d| classify_usb(d.vendor, d.product).map(|(role, label)| VrUsbDevice { device: d.clone(), role, label })).collect()
}

/// A display connector with a head-mounted display on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HmdDisplay {
    /// `card1-DP-2`.
    pub connector: String,
    /// The EDID's three-letter manufacturer ID: `VLV`, `HVR`, `OVR`.
    pub manufacturer: String,
    pub product: u16,
    /// The EDID's monitor name, when it has one.
    pub name: Option<String>,
    /// The GPU the connector belongs to (`0000:03:00.0`), which is the GPU to pass through
    /// for the guest to drive the headset.
    pub gpu: Option<String>,
}

/// The parts of an EDID that tell a headset: manufacturer, product code, monitor name.
pub fn parse_edid(edid: &[u8]) -> Option<(String, u16, Option<String>)> {
    if edid.len() < 128 || edid[..8] != [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0] {
        return None;
    }
    let id = u16::from_be_bytes([edid[8], edid[9]]);
    let letter = |shift: u16| char::from(b'A' - 1 + ((id >> shift) & 0x1f) as u8);
    let manufacturer: String = [letter(10), letter(5), letter(0)].into_iter().collect();
    let product = u16::from_le_bytes([edid[10], edid[11]]);
    // Four 18-byte descriptors; 0xfc is the monitor name.
    let name = (0..4).map(|i| &edid[54 + i * 18..72 + i * 18]).find(|d| d[..3] == [0, 0, 0] && d[3] == 0xfc).map(|d| {
        let text: String = d[5..].iter().take_while(|&&b| b != b'\n').map(|&b| char::from(b)).collect();
        text.trim().to_owned()
    });
    Some((manufacturer, product, name.filter(|n| !n.is_empty())))
}

/// Whether an EDID identity is a headset. This is the list the Linux kernel marks
/// `non-desktop` (so desktops leave the panel alone), which is the same question.
pub fn is_hmd(manufacturer: &str, product: u16) -> bool {
    match manufacturer {
        // HTC, Oculus, Valve, Pimax: every display they make is a headset.
        "HVR" | "OVR" | "VLV" | "PVR" | "PIM" => true,
        // Windows Mixed Reality headsets made by PC vendors.
        "ACR" => product == 0x7fce,
        "DEL" => product == 0x7fce,
        "SEC" => matches!(product, 0x144a | 0x5194),
        "LEN" => product == 0x0408,
        "FUJ" => product == 0x1970,
        "AUS" => product == 0xc102,
        // PlayStation VR.
        "SNY" => product == 0x0704,
        _ => false,
    }
}

/// The PCI device a sysfs path is under: the last path component that is a PCI address.
fn pci_ancestor(path: &Path) -> Option<String> {
    path.ancestors().filter_map(|p| p.file_name()?.to_str()).find(|n| super::pci::PciAddress::parse(n).is_some()).map(str::to_owned)
}

/// The connected connectors under `root` (`/sys/class/drm`) with a headset on them.
pub fn hmd_displays_in(root: &Path) -> Vec<HmdDisplay> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out: Vec<HmdDisplay> = entries
        .flatten()
        .filter_map(|e| {
            let connector = e.file_name().into_string().ok()?;
            // Connectors are `cardN-TYPE-M`; cards and render nodes have no dash.
            if !connector.starts_with("card") || !connector.contains('-') {
                return None;
            }
            let dir: PathBuf = e.path();
            if read_trim(&dir.join("status")).as_deref() != Some("connected") {
                return None;
            }
            let edid = std::fs::read(dir.join("edid")).ok()?;
            let (manufacturer, product, name) = parse_edid(&edid)?;
            if !is_hmd(&manufacturer, product) {
                return None;
            }
            let gpu = std::fs::canonicalize(&dir).ok().and_then(|p| pci_ancestor(&p));
            Some(HmdDisplay { connector, manufacturer, product, name, gpu })
        })
        .collect();
    out.sort_by(|a, b| a.connector.cmp(&b.connector));
    out
}

pub fn hmd_displays() -> Vec<HmdDisplay> {
    hmd_displays_in(Path::new("/sys/class/drm"))
}

/// Everything VR on the host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VrHardware {
    pub usb: Vec<VrUsbDevice>,
    pub displays: Vec<HmdDisplay>,
}

impl VrHardware {
    pub fn scan(usb: &[UsbDevice]) -> Self {
        Self { usb: usb_devices(usb), displays: hmd_displays() }
    }

    pub fn is_empty(&self) -> bool {
        self.usb.is_empty() && self.displays.is_empty()
    }

    /// The GPUs headsets are connected to.
    pub fn gpus(&self) -> Vec<String> {
        let mut out: Vec<String> = self.displays.iter().filter_map(|d| d.gpu.clone()).collect();
        out.sort();
        out.dedup();
        out
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    /// A minimal EDID: header, manufacturer, product, and a monitor name descriptor.
    fn edid(manufacturer: &str, product: u16, name: &str) -> Vec<u8> {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        let m: Vec<u16> = manufacturer.bytes().map(|b| (b - b'A' + 1) as u16).collect();
        e[8..10].copy_from_slice(&((m[0] << 10) | (m[1] << 5) | m[2]).to_be_bytes());
        e[10..12].copy_from_slice(&product.to_le_bytes());
        e[54..59].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        let mut text = name.as_bytes().to_vec();
        text.push(b'\n');
        text.resize(13, b' ');
        e[59..72].copy_from_slice(&text);
        e
    }

    #[test]
    fn edids() {
        let (m, p, n) = parse_edid(&edid("VLV", 0x91a8, "Index HMD")).unwrap();
        assert_eq!((m.as_str(), p, n.as_deref()), ("VLV", 0x91a8, Some("Index HMD")));
        assert!(is_hmd(&m, p));
        assert!(!is_hmd("DEL", 0x1234));
        assert!(is_hmd("DEL", 0x7fce));
        assert!(parse_edid(&[0u8; 128]).is_none());
        assert!(parse_edid(&[0u8; 10]).is_none());
    }

    #[test]
    fn usb_ids() {
        assert_eq!(classify_usb(0x28de, 0x2300).map(|c| c.0), Some(VrRole::Headset));
        assert_eq!(classify_usb(0x28de, 0x2101).map(|c| c.0), Some(VrRole::Tracking));
        // A Steam Controller and a Steam Deck are not VR hardware.
        assert!(classify_usb(0x28de, 0x1142).is_none());
        assert!(classify_usb(0x28de, 0x1205).is_none());
        assert!(classify_usb(0x2833, 0x0186).is_some());
        assert!(classify_usb(0x046d, 0xc52b).is_none());
    }

    #[test]
    fn sysfs_connectors() {
        let root = std::env::temp_dir().join(format!("vcube-drm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let pci = root.join("devices/0000:03:00.0/drm/card1");
        let connector = |name: &str, status: &str, e: Vec<u8>| {
            let d = pci.join(name);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("status"), format!("{status}\n")).unwrap();
            fs::write(d.join("edid"), e).unwrap();
            std::os::unix::fs::symlink(&d, root.join("class").join(name)).unwrap();
        };
        fs::create_dir_all(root.join("class")).unwrap();
        connector("card1-DP-1", "connected", edid("VLV", 0x91a8, "Index HMD"));
        connector("card1-DP-2", "connected", edid("DEL", 0x4321, "U2720Q"));
        connector("card1-DP-3", "disconnected", edid("HVR", 0xaa01, "Vive"));
        let found = hmd_displays_in(&root.join("class"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].connector, "card1-DP-1");
        assert_eq!(found[0].gpu.as_deref(), Some("0000:03:00.0"));
        fs::remove_dir_all(&root).unwrap();
    }
}
