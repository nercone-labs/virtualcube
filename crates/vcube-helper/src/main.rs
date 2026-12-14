//! vcube-helper: the few operations of VirtualCUBE that need root, run through pkexec.
//!
//! Every argument is checked strictly, and the user it acts for is the one pkexec reports
//! (`PKEXEC_UID`), never one named on the command line. Programs it runs get a fixed
//! environment and are found in fixed directories, not through `PATH`.
//!
//! ```text
//! vcube-helper vfio-bind ADDRESS...      bind PCI devices to vfio-pci, open their groups to the user
//! vcube-helper vfio-unbind ADDRESS...    give devices on vfio-pci back to their host drivers
//! vcube-helper hugepages COUNT           reserve COUNT 2 MiB huge pages
//! vcube-helper tap NAME BRIDGE QUEUES    create a multiqueue tap owned by the user, on BRIDGE
//! ```
//!
//! Devices that are never given to a guest: bridges, system peripherals (the IOMMU, timers,
//! DMA engines), memory controllers, SMBus controllers, the GPU the firmware booted on
//! (the host's console), any device with a disk behind it that the host uses (mounted, swap,
//! in a RAID, LVM, ZFS or btrfs volume), and GPUs that programs have open.

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashSet;
    use std::fs;
    use std::os::unix::fs::FileTypeExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    use vcube_core::config::valid_ifname;
    use vcube_core::host::pci::PciAddress;

    type Result<T = ()> = std::result::Result<T, String>;

    const PCI_DEVICES: &str = "/sys/bus/pci/devices";

    fn write(path: impl AsRef<Path>, value: &str) -> Result {
        let path = path.as_ref();
        fs::write(path, value).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The user pkexec runs the helper for. The helper must really be root: run any other
    /// way, `PKEXEC_UID` would be whatever the caller set.
    fn invoking_uid() -> Result<u32> {
        // SAFETY: geteuid has no preconditions.
        if unsafe { libc::geteuid() } != 0 {
            return Err("vcube-helper must run as root, through pkexec".into());
        }
        std::env::var("PKEXEC_UID").ok().and_then(|v| v.parse().ok()).ok_or_else(|| "run through pkexec (PKEXEC_UID is not set)".to_owned())
    }

    /// A system program, from the directories root's own are in: never through `PATH`.
    fn system_program(name: &str) -> Result<PathBuf> {
        ["/usr/sbin", "/usr/bin", "/sbin", "/bin"]
            .iter()
            .map(|d| Path::new(d).join(name))
            .find(|p| p.is_file())
            .ok_or_else(|| format!("{name} is not installed"))
    }

    /// Runs a system program with a fixed, minimal environment.
    fn run(name: &str, args: &[&str]) -> Result {
        let program = system_program(name)?;
        let status = Command::new(&program)
            .args(args)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .status()
            .map_err(|e| format!("{}: {e}", program.display()))?;
        if status.success() { Ok(()) } else { Err(format!("{name} {} failed ({status})", args.join(" "))) }
    }

    fn device_dir(addr: PciAddress) -> PathBuf {
        PathBuf::from(PCI_DEVICES).join(addr.to_string())
    }

    fn read_hex(path: &Path) -> Option<u32> {
        let text = fs::read_to_string(path).ok()?;
        u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
    }

    fn class(addr: PciAddress) -> Result<u32> {
        let dir = device_dir(addr);
        if !dir.is_dir() {
            return Err(format!("{addr}: no such PCI device"));
        }
        read_hex(&dir.join("class")).ok_or_else(|| format!("{addr}: cannot read its class"))
    }

    fn driver(addr: PciAddress) -> Option<String> {
        fs::read_link(device_dir(addr).join("driver")).ok().and_then(|p| p.file_name()?.to_str().map(str::to_owned))
    }

    /// The IOMMU group, which must be a number: it names a node under /dev/vfio.
    fn group(addr: PciAddress) -> Result<u32> {
        fs::read_link(device_dir(addr).join("iommu_group"))
            .ok()
            .and_then(|p| p.file_name()?.to_str()?.parse().ok())
            .ok_or_else(|| format!("{addr} has no IOMMU group: is the IOMMU enabled?"))
    }

    fn parse_addresses(args: &[String]) -> Result<Vec<PciAddress>> {
        if args.is_empty() {
            return Err("no PCI address".into());
        }
        if args.len() > 64 {
            return Err("too many PCI addresses".into());
        }
        let mut out: Vec<PciAddress> = Vec::new();
        for a in args {
            let addr = PciAddress::parse(a).ok_or_else(|| format!("{a:?} is not a PCI address"))?;
            if !out.contains(&addr) {
                out.push(addr);
            }
        }
        Ok(out)
    }

    /// Why a class of device is never passed through, if it is one.
    pub(crate) fn refused_class(class: u32) -> Option<&'static str> {
        match (class >> 16, (class >> 8) & 0xff) {
            (0x05, _) => Some("a memory controller"),
            (0x06, _) => Some("a bridge"),
            (0x08, _) => Some("a system peripheral"),
            (0x0c, 0x05) => Some("an SMBus controller"),
            _ => None,
        }
    }

    /// The block devices behind a PCI device (disks and partitions on an NVMe, SATA or USB
    /// controller), by kernel name, with everything stacked on them (device mapper, RAID).
    fn block_devices_behind(addr: PciAddress) -> HashSet<String> {
        let mut found = HashSet::new();
        let needle = format!("/{addr}/");
        if let Ok(entries) = fs::read_dir("/sys/class/block") {
            for e in entries.flatten() {
                if let (Ok(real), Some(name)) = (fs::canonicalize(e.path()), e.file_name().to_str())
                    && real.to_string_lossy().contains(&needle)
                {
                    found.insert(name.to_owned());
                }
            }
        }
        // NVMe multipath: a namespace's disk (nvme0n1) belongs to the subsystem, not to a
        // controller, which only lists its paths to it (nvme0c0n1).
        if let Ok(controllers) = fs::read_dir("/sys/class/nvme") {
            for c in controllers.flatten() {
                if !fs::canonicalize(c.path()).is_ok_and(|real| real.to_string_lossy().contains(&needle)) {
                    continue;
                }
                for e in fs::read_dir(c.path()).into_iter().flatten().flatten() {
                    if let Some(head) = e.file_name().to_str().and_then(nvme_head) {
                        found.insert(head);
                    }
                }
            }
        }
        // The partitions of those disks: a multipath head's are not under the PCI device.
        for disk in found.clone() {
            for e in fs::read_dir(Path::new("/sys/class/block").join(&disk)).into_iter().flatten().flatten() {
                if e.path().join("partition").is_file()
                    && let Some(name) = e.file_name().to_str()
                {
                    found.insert(name.to_owned());
                }
            }
        }
        // Holders: dm-0 on nvme0n1p3, md127 on sda1 and so on.
        let mut queue: Vec<String> = found.iter().cloned().collect();
        while let Some(name) = queue.pop() {
            let Ok(holders) = fs::read_dir(Path::new("/sys/class/block").join(&name).join("holders")) else { continue };
            for h in holders.flatten() {
                if let Some(h) = h.file_name().to_str()
                    && found.insert(h.to_owned())
                {
                    queue.push(h.to_owned());
                }
            }
        }
        found
    }

    /// The disk of an NVMe namespace or of a path to one: `nvme0n1` for `nvme0n1` and for
    /// `nvme0c1n1` (subsystem 0, controller 1, namespace 1). Anything else has none.
    pub(crate) fn nvme_head(name: &str) -> Option<String> {
        fn number(s: &str) -> Option<(&str, &str)> {
            let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            (end > 0).then(|| s.split_at(end))
        }
        let (subsystem, rest) = number(name.strip_prefix("nvme")?)?;
        let rest = match rest.strip_prefix('c') {
            Some(path) => number(path)?.1,
            None => rest,
        };
        let (namespace, rest) = number(rest.strip_prefix('n')?)?;
        rest.is_empty().then(|| format!("nvme{subsystem}n{namespace}"))
    }

    /// The device number of a block device, from sysfs (`259:3`).
    fn block_dev_number(name: &str) -> Option<(u32, u32)> {
        let text = fs::read_to_string(Path::new("/sys/class/block").join(name).join("dev")).ok()?;
        let (major, minor) = text.trim().split_once(':')?;
        Some((major.parse().ok()?, minor.parse().ok()?))
    }

    /// A block device of `names` that something holds: opening it exclusively fails with
    /// EBUSY while a file system is mounted on it (in any mount namespace, also as /dev/root),
    /// while it is swap, or while it is part of a RAID, device-mapper, ZFS or btrfs volume.
    fn claimed(names: &HashSet<String>) -> Option<String> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        for name in names {
            let Some((major, minor)) = block_dev_number(name) else { continue };
            let node = Path::new("/dev").join(name);
            // Only the node of this very device: never a link or another device by the name.
            // (Paths to multipath namespaces have none.)
            let Ok(meta) = fs::symlink_metadata(&node) else { continue };
            if !meta.file_type().is_block_device() || meta.rdev() != libc::makedev(major, minor) {
                continue;
            }
            let opened = fs::OpenOptions::new().read(true).custom_flags(libc::O_EXCL | libc::O_NONBLOCK).open(&node);
            if opened.is_err_and(|e| e.raw_os_error() == Some(libc::EBUSY)) {
                return Some(node.display().to_string());
            }
        }
        None
    }

    /// A mount source or swap name, as the kernel name of its block device: `/dev/nvme0n1p3`,
    /// and links like `/dev/mapper/root` or `/dev/disk/by-uuid/...`, resolved.
    fn kernel_name(source: &str) -> Option<String> {
        let path = Path::new(source);
        if !path.starts_with("/dev") {
            return None;
        }
        let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        real.file_name()?.to_str().map(str::to_owned)
    }

    /// Unescapes the octal escapes (`\040` for a space) of /proc's mount and swap tables.
    fn unescape(field: &str) -> String {
        let bytes = field.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\\'
                && i + 3 < bytes.len()
                && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 4]).unwrap_or("x"), 8)
            {
                out.push(v);
                i += 4;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// The mounts in /proc/self/mountinfo, as their device numbers (`259:3`) and sources
    /// (the field after " - " and the type), and the active swap areas, as sources.
    fn mounted_sources() -> Vec<(Option<String>, String)> {
        let mut out = Vec::new();
        if let Ok(info) = fs::read_to_string("/proc/self/mountinfo") {
            for line in info.lines() {
                if let Some((fields, rest)) = line.split_once(" - ")
                    && let Some(source) = rest.split(' ').nth(1)
                {
                    out.push((fields.split(' ').nth(2).map(str::to_owned), unescape(source)));
                }
            }
        }
        if let Ok(swaps) = fs::read_to_string("/proc/swaps") {
            out.extend(swaps.lines().skip(1).filter_map(|l| l.split_whitespace().next()).map(|s| (None, unescape(s))));
        }
        out
    }

    /// Storage behind `addr` that the host uses: a block device something holds exclusively,
    /// or failing that test (it needs root), a mounted file system or active swap on one.
    fn storage_in_use(addr: PciAddress) -> Option<String> {
        let behind = block_devices_behind(addr);
        if behind.is_empty() {
            return None;
        }
        if let Some(node) = claimed(&behind) {
            return Some(node);
        }
        let numbers: HashSet<String> = behind.iter().filter_map(|n| block_dev_number(n)).map(|(major, minor)| format!("{major}:{minor}")).collect();
        mounted_sources().into_iter().find_map(|(number, source)| {
            let ours = number.is_some_and(|n| numbers.contains(&n)) || kernel_name(&source).is_some_and(|name| behind.contains(&name));
            ours.then_some(source)
        })
    }

    /// The device numbers of the DRM nodes (card and render node) of `addr`.
    fn drm_nodes(addr: PciAddress) -> HashSet<u64> {
        let mut out = HashSet::new();
        for e in fs::read_dir(device_dir(addr).join("drm")).into_iter().flatten().flatten() {
            if let Ok(text) = fs::read_to_string(e.path().join("dev"))
                && let Some((major, minor)) = text.trim().split_once(':')
                && let (Ok(major), Ok(minor)) = (major.parse(), minor.parse())
            {
                out.insert(libc::makedev(major, minor));
            }
        }
        out
    }

    /// The processes that have a DRM node of `addr` open (a compositor, a game, a GPU
    /// monitor), as "name (pid)": unbinding the GPU would pull it from under them.
    fn drm_users(addr: PciAddress) -> Vec<String> {
        use std::os::unix::fs::MetadataExt;
        let nodes = drm_nodes(addr);
        if nodes.is_empty() {
            return Vec::new();
        }
        let mut users = Vec::new();
        for p in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(pid) = p.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let uses = fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten().any(|fd| {
                // Sockets, pipes and the like name no file: only paths are looked at. The
                // metadata is of the open file itself, wherever its process sees it.
                fs::read_link(fd.path()).is_ok_and(|l| l.starts_with("/"))
                    && fs::metadata(fd.path()).is_ok_and(|m| m.file_type().is_char_device() && nodes.contains(&m.rdev()))
            });
            if uses {
                let name = fs::read_to_string(p.path().join("comm")).unwrap_or_default();
                users.push(format!("{} ({pid})", name.trim()));
            }
        }
        users
    }

    /// Refuses devices the host cannot do without.
    fn check_bindable(addr: PciAddress) -> Result {
        if let Some(what) = refused_class(class(addr)?) {
            return Err(format!("{addr} is {what} and cannot be passed through"));
        }
        if fs::read_to_string(device_dir(addr).join("boot_vga")).is_ok_and(|v| v.trim() == "1") && driver(addr).as_deref() != Some("vfio-pci") {
            return Err(format!("{addr} is the GPU the host booted on and shows its console: pass through another GPU, or bind this one to vfio-pci at boot"));
        }
        if let Some(source) = storage_in_use(addr) {
            return Err(format!("{addr} holds {source}, which the host uses (mounted, swap, or in a RAID, LVM, ZFS or btrfs volume)"));
        }
        let users = drm_users(addr);
        if !users.is_empty() {
            let more = if users.len() > 5 { format!(" and {} more", users.len() - 5) } else { String::new() };
            return Err(format!(
                "{addr} is a GPU in use by {}{more}: close them (or sign out of a desktop on it) first",
                users[..users.len().min(5)].join(", ")
            ));
        }
        Ok(())
    }

    /// Waits for udev to create a device node, up to `timeout`.
    fn wait_for_node(node: &Path, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if node.exists() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn vfio_bind(args: &[String]) -> Result {
        let uid = invoking_uid()?;
        let addrs = parse_addresses(args)?;
        // Every device is checked before any is touched.
        for &addr in &addrs {
            check_bindable(addr)?;
            group(addr)?;
        }
        if !Path::new("/sys/bus/pci/drivers/vfio-pci").exists() {
            run("modprobe", &["vfio-pci"])?;
        }
        // The devices this call moves: given back to their host drivers when a later step
        // fails, not left driverless with an override.
        let mut moved = Vec::new();
        let result = addrs.iter().try_for_each(|&addr| bind_one(addr, uid, &mut moved));
        if result.is_err() {
            for &addr in &moved {
                let dir = device_dir(addr);
                let _ = write(dir.join("driver_override"), "\n");
                if driver(addr).as_deref() == Some("vfio-pci") {
                    let _ = write(dir.join("driver/unbind"), &addr.to_string());
                }
                let _ = write("/sys/bus/pci/drivers_probe", &addr.to_string());
            }
        }
        result
    }

    /// Binds one device to vfio-pci and gives its group to `uid`; `moved` gets it as soon as
    /// it is touched.
    fn bind_one(addr: PciAddress, uid: u32, moved: &mut Vec<PciAddress>) -> Result {
        let dir = device_dir(addr);
        let current = driver(addr);
        if current.as_deref() != Some("vfio-pci") {
            moved.push(addr);
            write(dir.join("driver_override"), "vfio-pci")?;
            if current.is_some() {
                write(dir.join("driver/unbind"), &addr.to_string())?;
            }
            write("/sys/bus/pci/drivers_probe", &addr.to_string())?;
            if driver(addr).as_deref() != Some("vfio-pci") {
                return Err(format!("{addr} did not bind to vfio-pci (see the kernel log)"));
            }
        }
        let node = PathBuf::from("/dev/vfio").join(group(addr)?.to_string());
        if !wait_for_node(&node, Duration::from_secs(5)) {
            return Err(format!("{} did not appear", node.display()));
        }
        // Only the character device udev made: never a link or a file put there.
        let meta = fs::symlink_metadata(&node).map_err(|e| format!("{}: {e}", node.display()))?;
        if !meta.file_type().is_char_device() {
            return Err(format!("{} is not a device node", node.display()));
        }
        std::os::unix::fs::lchown(&node, Some(uid), None).map_err(|e| format!("{}: {e}", node.display()))
    }

    fn vfio_unbind(args: &[String]) -> Result {
        invoking_uid()?;
        let addrs = parse_addresses(args)?;
        // Only devices that are on vfio-pci (or were left driverless with VirtualCUBE's
        // override): any other device is the host's, and unbinding it would take it away.
        let mut release = Vec::new();
        for addr in addrs {
            class(addr)?;
            let current = driver(addr);
            let overridden = fs::read_to_string(device_dir(addr).join("driver_override")).is_ok_and(|v| v.trim() == "vfio-pci");
            if current.as_deref() == Some("vfio-pci") || (current.is_none() && overridden) {
                release.push(addr);
            } else {
                eprintln!("vcube-helper: {addr} is not on vfio-pci (its driver is {}): left as it is", current.as_deref().unwrap_or("none"));
            }
        }
        for addr in release {
            let dir = device_dir(addr);
            write(dir.join("driver_override"), "\n")?;
            if driver(addr).is_some() {
                write(dir.join("driver/unbind"), &addr.to_string())?;
            }
            write("/sys/bus/pci/drivers_probe", &addr.to_string())?;
        }
        Ok(())
    }

    /// The most 2 MiB pages that may be reserved: three quarters of the memory.
    pub(crate) fn hugepages_allowed(count: u64, total_kib: u64) -> bool {
        count.checked_mul(2048).is_some_and(|kib| kib <= total_kib / 4 * 3)
    }

    fn hugepages(args: &[String]) -> Result {
        invoking_uid()?;
        let [count] = args else { return Err("hugepages COUNT".into()) };
        if count.is_empty() || !count.bytes().all(|b| b.is_ascii_digit()) {
            return Err("COUNT is not a number".into());
        }
        let count: u64 = count.parse().map_err(|_| "COUNT is too large")?;
        let total_kib: u64 = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|m| m.lines().find_map(|l| l.strip_prefix("MemTotal:")?.trim().strip_suffix(" kB")?.parse().ok()))
            .unwrap_or(0);
        if !hugepages_allowed(count, total_kib) {
            return Err("that is more than three quarters of the memory".into());
        }
        // The 2 MiB pool by name: /proc/sys/vm/nr_hugepages is the default size's, which
        // is not 2 MiB everywhere (512 MiB on AArch64 kernels with 64 KiB pages).
        let pool = Path::new("/sys/kernel/mm/hugepages/hugepages-2048kB/nr_hugepages");
        if !pool.exists() {
            return Err("this kernel has no 2 MiB huge pages".into());
        }
        write(pool, &count.to_string())
    }

    /// An interface name that is also safe as an argument of `ip`: no leading dash.
    pub(crate) fn plain_ifname(name: &str) -> bool {
        valid_ifname(name) && !name.starts_with('-') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    }

    fn tap(args: &[String]) -> Result {
        let uid = invoking_uid()?;
        let [name, bridge, queues] = args else { return Err("tap NAME BRIDGE QUEUES".into()) };
        if !plain_ifname(name) || !plain_ifname(bridge) || !name.starts_with("vcube") {
            return Err("interface names must be short and plain, and taps start with \"vcube\"".into());
        }
        let queues: u32 = queues.parse().map_err(|_| "QUEUES is not a number")?;
        if !(1..=16).contains(&queues) {
            return Err("QUEUES must be 1 to 16".into());
        }
        if !Path::new("/sys/class/net").join(bridge).join("bridge").is_dir() {
            return Err(format!("{bridge} is not a bridge"));
        }
        if Path::new("/sys/class/net").join(name).exists() {
            return Err(format!("{name} exists already"));
        }
        let uid = uid.to_string();
        let mut add = vec!["tuntap", "add", "dev", name, "mode", "tap", "user", &uid, "vnet_hdr"];
        if queues > 1 {
            add.push("multi_queue");
        }
        run("ip", &add)?;
        let attached = run("ip", &["link", "set", "dev", name, "master", bridge]).and_then(|()| run("ip", &["link", "set", "dev", name, "up"]));
        if attached.is_err() {
            // Not left behind half made.
            let _ = run("ip", &["tuntap", "del", "dev", name, "mode", "tap"]);
        }
        attached
    }

    pub fn main() -> std::process::ExitCode {
        let args: Vec<String> = match std::env::args_os().skip(1).map(|a| a.into_string()).collect() {
            Ok(args) => args,
            Err(_) => {
                eprintln!("vcube-helper: an argument is not UTF-8");
                return std::process::ExitCode::FAILURE;
            }
        };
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
            assert!(plain_ifname("vcube0"));
            assert!(plain_ifname("virbr0"));
            assert!(!plain_ifname("vcube0;rm"));
            assert!(!plain_ifname("-batch"));
            assert!(!plain_ifname("a b"));
            assert!(!plain_ifname("a-name-that-is-far-too-long"));
            assert!(!plain_ifname(""));
        }

        #[test]
        fn addresses() {
            assert!(parse_addresses(&["0000:01:00.0".into(), "bad".into()]).is_err());
            assert!(parse_addresses(&[]).is_err());
            assert_eq!(parse_addresses(&["0000:01:00.0".into(), "01:00.0".into()]).unwrap().len(), 1);
        }

        #[test]
        fn classes() {
            assert!(refused_class(0x060400).is_some()); // PCI bridge
            assert!(refused_class(0x080600).is_some()); // IOMMU
            assert!(refused_class(0x0c0500).is_some()); // SMBus
            assert!(refused_class(0x050000).is_some()); // RAM controller
            assert!(refused_class(0x030000).is_none()); // VGA
            assert!(refused_class(0x0c0330).is_none()); // xHCI
            assert!(refused_class(0x010802).is_none()); // NVMe
        }

        #[test]
        fn hugepage_limits() {
            assert!(hugepages_allowed(0, 0));
            assert!(hugepages_allowed(1024, 4 << 20)); // 2 GiB of 4 GiB
            assert!(!hugepages_allowed(2048, 4 << 20)); // all 4 GiB
            // Would overflow when counted in KiB.
            assert!(!hugepages_allowed(u64::MAX / 1024, u64::MAX));
        }

        /// The controller of the disk the root file system is on is refused (where the root
        /// is on a PCI disk at all: containers and CI runners may have none).
        #[test]
        fn root_disk_controller_is_found() {
            let Some(source) = fs::read_to_string("/proc/self/mountinfo").ok().and_then(|info| {
                info.lines().find(|l| l.split(' ').nth(4) == Some("/")).and_then(|l| Some(l.split_once(" - ")?.1.split(' ').nth(1)?.to_owned()))
            }) else {
                return;
            };
            let Some(name) = kernel_name(&source) else { return };
            let Ok(real) = fs::canonicalize(Path::new("/sys/class/block").join(&name)) else { return };
            let Some(addr) = real.ancestors().filter_map(|p| PciAddress::parse(p.file_name()?.to_str()?)).next() else { return };
            assert!(storage_in_use(addr).is_some(), "{source} on {addr}");
        }

        #[test]
        fn nvme_heads() {
            assert_eq!(nvme_head("nvme0n1").as_deref(), Some("nvme0n1"));
            assert_eq!(nvme_head("nvme1c2n3").as_deref(), Some("nvme1n3"));
            assert_eq!(nvme_head("nvme0n1p2"), None);
            assert_eq!(nvme_head("nvme0"), None);
            assert_eq!(nvme_head("nvme0c1"), None);
            assert_eq!(nvme_head("sda"), None);
        }

        #[test]
        fn mount_table_escapes() {
            assert_eq!(unescape("/dev/disk/by-label/my\\040disk"), "/dev/disk/by-label/my disk");
            assert_eq!(unescape("plain"), "plain");
            assert_eq!(unescape("trailing\\04"), "trailing\\04");
            assert_eq!(kernel_name("tmpfs"), None);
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
