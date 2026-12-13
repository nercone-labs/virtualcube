//! vcube-helper: the few operations of VirtualCUBE that need root, run through pkexec.
//!
//! Every argument is checked strictly, and the user it acts for is the one pkexec reports
//! (`PKEXEC_UID`), never one named on the command line.
//!
//! ```text
//! vcube-helper vfio-bind ADDRESS...      bind PCI devices to vfio-pci, open their groups to the user
//! vcube-helper vfio-unbind ADDRESS...    give them back to their host drivers
//! vcube-helper hugepages COUNT           reserve COUNT 2 MiB huge pages
//! vcube-helper tap NAME BRIDGE QUEUES    create a multiqueue tap owned by the user, on BRIDGE
//! ```

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use vcube_core::host::pci::PciAddress;

    type Result<T = ()> = std::result::Result<T, String>;

    fn write(path: impl AsRef<Path>, value: &str) -> Result {
        let path = path.as_ref();
        fs::write(path, value).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn invoking_uid() -> Result<u32> {
        std::env::var("PKEXEC_UID").ok().and_then(|v| v.parse().ok()).ok_or_else(|| "run through pkexec".to_owned())
    }

    fn device_dir(addr: PciAddress) -> PathBuf {
        PathBuf::from("/sys/bus/pci/devices").join(addr.to_string())
    }

    fn class(addr: PciAddress) -> Result<u32> {
        let text = fs::read_to_string(device_dir(addr).join("class")).map_err(|_| format!("{addr}: no such PCI device"))?;
        u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).map_err(|e| e.to_string())
    }

    fn group(addr: PciAddress) -> Result<String> {
        fs::read_link(device_dir(addr).join("iommu_group"))
            .ok()
            .and_then(|p| p.file_name()?.to_str().map(str::to_owned))
            .ok_or_else(|| format!("{addr} has no IOMMU group: is the IOMMU enabled?"))
    }

    fn parse_addresses(args: &[String]) -> Result<Vec<PciAddress>> {
        if args.is_empty() {
            return Err("no PCI address".into());
        }
        args.iter().map(|a| PciAddress::parse(a).ok_or_else(|| format!("{a} is not a PCI address"))).collect()
    }

    fn vfio_bind(args: &[String]) -> Result {
        let uid = invoking_uid()?;
        let addrs = parse_addresses(args)?;
        for &addr in &addrs {
            // Host bridges, PCI bridges and the like are never given away.
            let base = class(addr)? >> 16;
            if base == 0x06 || base == 0x08 {
                return Err(format!("{addr} is a bridge or system device and cannot be passed through"));
            }
        }
        let _ = Command::new("modprobe").arg("vfio-pci").status();
        for &addr in &addrs {
            let dir = device_dir(addr);
            let current = fs::read_link(dir.join("driver")).ok().and_then(|p| p.file_name()?.to_str().map(str::to_owned));
            if current.as_deref() != Some("vfio-pci") {
                write(dir.join("driver_override"), "vfio-pci")?;
                if current.is_some() {
                    write(dir.join("driver/unbind"), &addr.to_string())?;
                }
                write("/sys/bus/pci/drivers_probe", &addr.to_string())?;
            }
            let node = PathBuf::from("/dev/vfio").join(group(addr)?);
            // udev creates the node a moment after the bind.
            for _ in 0..50 {
                if node.exists() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            std::os::unix::fs::chown(&node, Some(uid), None).map_err(|e| format!("{}: {e}", node.display()))?;
        }
        Ok(())
    }

    fn vfio_unbind(args: &[String]) -> Result {
        invoking_uid()?;
        for addr in parse_addresses(args)? {
            let dir = device_dir(addr);
            write(dir.join("driver_override"), "\n")?;
            if dir.join("driver").exists() {
                write(dir.join("driver/unbind"), &addr.to_string())?;
            }
            write("/sys/bus/pci/drivers_probe", &addr.to_string())?;
        }
        Ok(())
    }

    fn hugepages(args: &[String]) -> Result {
        invoking_uid()?;
        let [count] = args else { return Err("hugepages COUNT".into()) };
        let count: u64 = count.parse().map_err(|_| "COUNT is not a number")?;
        // Never more than three quarters of memory.
        let total_kib: u64 = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|m| m.lines().find_map(|l| l.strip_prefix("MemTotal:")?.trim().strip_suffix(" kB")?.parse().ok()))
            .unwrap_or(0);
        if count * 2048 > total_kib / 4 * 3 {
            return Err("that is more than three quarters of the memory".into());
        }
        write("/proc/sys/vm/nr_hugepages", &count.to_string())
    }

    fn valid_ifname(name: &str) -> bool {
        !name.is_empty() && name.len() < 16 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }

    fn tap(args: &[String]) -> Result {
        let uid = invoking_uid()?;
        let [name, bridge, queues] = args else { return Err("tap NAME BRIDGE QUEUES".into()) };
        if !valid_ifname(name) || !valid_ifname(bridge) || !name.starts_with("vcube") {
            return Err("interface names must be short and plain, and taps start with \"vcube\"".into());
        }
        let queues: u32 = queues.parse().map_err(|_| "QUEUES is not a number")?;
        if !(1..=16).contains(&queues) {
            return Err("QUEUES must be 1 to 16".into());
        }
        if !Path::new("/sys/class/net").join(bridge).join("bridge").exists() {
            return Err(format!("{bridge} is not a bridge"));
        }
        let ip = |args: &[&str]| -> Result {
            let status = Command::new("ip").args(args).status().map_err(|e| format!("ip: {e}"))?;
            if status.success() { Ok(()) } else { Err(format!("ip {} failed", args.join(" "))) }
        };
        let uid = uid.to_string();
        let mut add = vec!["tuntap", "add", "dev", name, "mode", "tap", "user", &uid, "vnet_hdr"];
        if queues > 1 {
            add.push("multi_queue");
        }
        ip(&add)?;
        ip(&["link", "set", name, "master", bridge])?;
        ip(&["link", "set", name, "up"])
    }

    pub fn main() -> std::process::ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let result = match args.first().map(String::as_str) {
            Some("vfio-bind") => vfio_bind(&args[1..]),
            Some("vfio-unbind") => vfio_unbind(&args[1..]),
            Some("hugepages") => hugepages(&args[1..]),
            Some("tap") => tap(&args[1..]),
            _ => Err("usage: vcube-helper vfio-bind|vfio-unbind|hugepages|tap ...".into()),
        };
        match result {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("vcube-helper: {e}");
                std::process::ExitCode::FAILURE
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn interface_names() {
            assert!(valid_ifname("vcube0"));
            assert!(!valid_ifname("vcube0;rm"));
            assert!(!valid_ifname("a-name-that-is-far-too-long"));
            assert!(parse_addresses(&["0000:01:00.0".into(), "bad".into()]).is_err());
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("vcube-helper runs on Linux only");
    std::process::exit(1);
}
