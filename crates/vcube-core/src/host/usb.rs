//! USB devices of the host, from sysfs.

use super::{read_hex, read_trim};
use std::path::Path;

/// A USB device of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbDevice {
    pub bus: u32,
    pub address: u32,
    /// The port path within the bus, `2.1`.
    pub port: String,
    pub vendor: u16,
    pub product: u16,
    pub manufacturer: String,
    pub name: String,
    /// The class of the device or, for class 0, of its first interface.
    pub class: u8,
}

impl UsbDevice {
    /// `046d:c52b`, the ID form of a passthrough entry.
    pub fn id(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor, self.product)
    }

    /// `3-2.1`, the port form of a passthrough entry.
    pub fn port_id(&self) -> String {
        format!("{}-{}", self.bus, self.port)
    }

    pub fn display_name(&self) -> String {
        match (self.manufacturer.is_empty(), self.name.is_empty()) {
            (false, false) => format!("{} {}", self.manufacturer, self.name),
            (true, false) => self.name.clone(),
            (false, true) => self.manufacturer.clone(),
            (true, true) => self.id(),
        }
    }

    /// A hub (class 9), which is not passed through.
    pub fn is_hub(&self) -> bool {
        self.class == 9
    }

    /// The `/dev/bus/usb` node QEMU opens.
    pub fn node(&self) -> String {
        format!("/dev/bus/usb/{:03}/{:03}", self.bus, self.address)
    }
}

/// Every USB device under `root` (`/sys/bus/usb/devices`), hubs and root hubs left out.
pub fn list_in(root: &Path) -> Vec<UsbDevice> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out: Vec<UsbDevice> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            // Devices are `bus-port[.port...]`; interfaces have a colon, root hubs are `usbN`.
            if name.contains(':') || name.starts_with("usb") {
                return None;
            }
            let (_, port) = name.split_once('-')?;
            let dir = entry.path();
            let mut class = read_hex(&dir.join("bDeviceClass")).unwrap_or(0) as u8;
            if class == 0 {
                class = read_hex(&dir.join(format!("{name}:1.0/bInterfaceClass"))).unwrap_or(0) as u8;
            }
            Some(UsbDevice {
                bus: read_trim(&dir.join("busnum"))?.parse().ok()?,
                address: read_trim(&dir.join("devnum"))?.parse().ok()?,
                port: port.to_owned(),
                vendor: read_hex(&dir.join("idVendor"))? as u16,
                product: read_hex(&dir.join("idProduct"))? as u16,
                manufacturer: read_trim(&dir.join("manufacturer")).unwrap_or_default(),
                name: read_trim(&dir.join("product")).unwrap_or_default(),
                class,
            })
        })
        .filter(|d| !d.is_hub())
        .collect();
    out.sort_by(|a, b| (a.bus, &a.port).cmp(&(b.bus, &b.port)));
    out
}

pub fn list() -> Vec<UsbDevice> {
    list_in(Path::new("/sys/bus/usb/devices"))
}

// The fake sysfs tree has names with ':', which Windows does not allow.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sysfs() {
        let root = std::env::temp_dir().join(format!("vcube-usb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dev = |name: &str, class: &str, vendor: &str| {
            let d = root.join(name);
            fs::create_dir_all(&d).unwrap();
            for (f, v) in [("busnum", "3"), ("devnum", "7"), ("idVendor", vendor), ("idProduct", "c52b"), ("bDeviceClass", class), ("product", "Receiver")] {
                fs::write(d.join(f), format!("{v}\n")).unwrap();
            }
        };
        dev("3-2.1", "00", "046d");
        dev("3-1", "09", "1d6b");
        fs::create_dir_all(root.join("usb3")).unwrap();
        fs::create_dir_all(root.join("3-2.1:1.0")).unwrap();
        let list = list_in(&root);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id(), "046d:c52b");
        assert_eq!(list[0].port_id(), "3-2.1");
        assert_eq!(list[0].node(), "/dev/bus/usb/003/007");
        fs::remove_dir_all(&root).unwrap();
    }
}
