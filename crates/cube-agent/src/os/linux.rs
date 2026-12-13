//! Linux: systemd, sysfs, v4l2loopback, and the desktop's own tools for the session.

use super::{GpuInfo, GuestInfo};
use crate::link::Transport;
use cube_protocol::features;
use cube_protocol::message::{OsFamily, PowerAction, gpu_api};
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};

/// What the Linux agent can do.
pub const FEATURES: u64 =
    features::CLIPBOARD | features::TIME_SYNC | features::NET_TUNING | features::GPU_INFO | features::DISPLAY_RESIZE | features::POWER | features::CAMERA;

/// Where the service listens for session helpers.
pub const SESSION_SOCKET: &str = "/run/cube-agent/session.sock";

pub fn open_transport() -> io::Result<Box<dyn Transport>> {
    Ok(Box::new(crate::transport::linux::LinuxTransport::open()?))
}

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).map(|s| s.trim().to_owned()).unwrap_or_default()
}

fn os_release(key: &str) -> Option<String> {
    let text = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).ok()?;
    text.lines().find_map(|l| Some(l.strip_prefix(key)?.strip_prefix('=')?.trim_matches('"').to_owned()))
}

fn addresses() -> String {
    // getifaddrs: every IPv4 and global IPv6 address of interfaces other than loopback.
    let mut out = Vec::new();
    // SAFETY: getifaddrs fills `list` only when it succeeds; the list (null-terminated, with
    // each ifa_addr null or pointing at a sockaddr of its sa_family) stays valid until
    // freeifaddrs below. as_ref() turns each pointer into a reference only when it is not null.
    unsafe {
        let mut list = std::mem::MaybeUninit::<*mut libc::ifaddrs>::uninit();
        if libc::getifaddrs(list.as_mut_ptr()) != 0 {
            return String::new();
        }
        let list = list.assume_init();
        let mut cur = list.cast_const();
        while let Some(ifa) = cur.as_ref() {
            if let Some(addr) = ifa.ifa_addr.cast_const().as_ref()
                && ifa.ifa_flags & libc::IFF_LOOPBACK as u32 == 0
            {
                match addr.sa_family as i32 {
                    libc::AF_INET => {
                        let a = &*(addr as *const libc::sockaddr).cast::<libc::sockaddr_in>();
                        out.push(std::net::Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)).to_string());
                    }
                    libc::AF_INET6 => {
                        let a = &*(addr as *const libc::sockaddr).cast::<libc::sockaddr_in6>();
                        let ip = std::net::Ipv6Addr::from(a.sin6_addr.s6_addr);
                        if ip.segments()[0] & 0xffc0 != 0xfe80 {
                            out.push(ip.to_string());
                        }
                    }
                    _ => {}
                }
            }
            cur = ifa.ifa_next.cast_const();
        }
        libc::freeifaddrs(list);
    }
    out.join(",")
}

pub fn guest_info() -> GuestInfo {
    GuestInfo {
        os: OsFamily::Linux,
        os_name: os_release("PRETTY_NAME").unwrap_or_else(|| "Linux".into()),
        kernel: read("/proc/sys/kernel/osrelease"),
        hostname: read("/proc/sys/kernel/hostname"),
        addresses: addresses(),
    }
}

fn any_file(dirs: &[&str], pred: impl Fn(&str) -> bool) -> bool {
    dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().any(|e| e.file_name().to_str().is_some_and(&pred))
}

const LIB_DIRS: &[&str] = &["/usr/lib64", "/usr/lib", "/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu", "/opt/rocm/lib"];

pub fn gpu_info() -> GpuInfo {
    let mut apis = 0;
    let mut renderer = String::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("renderD") {
                let driver =
                    std::fs::read_link(e.path().join("device/driver")).ok().and_then(|p| p.file_name()?.to_str().map(str::to_owned)).unwrap_or_default();
                if renderer.is_empty() || driver != "virtio_gpu" {
                    renderer = driver;
                }
                apis |= gpu_api::OPENGL;
            }
        }
    }
    let icds = ["/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d"];
    let venus = any_file(&icds, |n| n.starts_with("virtio_icd"));
    if any_file(&icds, |n| n.ends_with(".json") && !n.starts_with("lvp_icd")) {
        apis |= gpu_api::VULKAN;
    }
    if any_file(&["/etc/OpenCL/vendors"], |n| n.ends_with(".icd")) {
        apis |= gpu_api::OPENCL;
    }
    if any_file(LIB_DIRS, |n| n.starts_with("libamdhip64.so")) {
        apis |= gpu_api::HIP;
    }
    if any_file(LIB_DIRS, |n| n.starts_with("libcuda.so")) {
        apis |= gpu_api::CUDA;
    }
    if any_file(&["/usr/lib64/dri", "/usr/lib/dri", "/usr/lib/x86_64-linux-gnu/dri"], |n| n.ends_with("_drv_video.so")) {
        apis |= gpu_api::VAAPI;
    }
    if renderer == "virtio_gpu" && venus {
        renderer = "virtio-gpu (Venus)".into();
    }
    let driver = if any_file(LIB_DIRS, |n| n.starts_with("libvulkan_virtio")) { "Mesa".to_owned() } else { String::new() };
    GpuInfo { apis, renderer, driver }
}

pub fn set_time(unix_nanos: i64) -> io::Result<()> {
    let ts = libc::timespec { tv_sec: unix_nanos.div_euclid(1_000_000_000) as _, tv_nsec: unix_nanos.rem_euclid(1_000_000_000) as _ };
    // SAFETY: a valid timespec.
    if unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &ts) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // Keep the hardware clock in step, as NTP would.
    let _ = Command::new("hwclock").arg("--systohc").stdout(Stdio::null()).stderr(Stdio::null()).status();
    Ok(())
}

pub fn power(action: PowerAction) -> io::Result<()> {
    let verb = match action {
        PowerAction::Shutdown => "poweroff",
        PowerAction::Reboot => "reboot",
        PowerAction::Suspend => "suspend",
        PowerAction::LockScreen => {
            return Command::new("loginctl").arg("lock-sessions").status().map(|_| ());
        }
    };
    if Command::new("systemctl").arg(verb).status().is_ok_and(|s| s.success()) {
        return Ok(());
    }
    // Without systemd (OpenRC, busybox): the classic commands, then the system call.
    let classic = match action {
        PowerAction::Shutdown => "poweroff",
        PowerAction::Reboot => "reboot",
        _ => return Err(io::Error::other(format!("systemctl {verb} failed"))),
    };
    if Command::new(classic).status().is_ok_and(|s| s.success()) {
        return Ok(());
    }
    // SAFETY: flushes file systems, then stops the machine; this process runs as root.
    unsafe {
        libc::sync();
        libc::reboot(if action == PowerAction::Reboot { libc::RB_AUTOBOOT } else { libc::RB_POWER_OFF });
    }
    Err(io::Error::last_os_error())
}

/// Spreads the interface with `mac` over `queues` queue pairs, as many as the host gave it.
pub fn net_tune(mac: [u8; 6], queues: u32) -> io::Result<()> {
    let want = mac.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":");
    let iface = std::fs::read_dir("/sys/class/net")?
        .flatten()
        .find(|e| read(e.path().join("address")) == want)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no interface with {want}")))?;
    let name = iface.file_name().to_string_lossy().into_owned();
    let status = Command::new("ethtool").args(["-L", &name, "combined", &queues.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    if !status.success() {
        return Err(io::Error::other(format!("ethtool -L {name} combined {queues} failed")));
    }
    // Spread receive work over the CPUs that take each queue's interrupts.
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let mask = if cpus >= 32 { "ffffffff".to_owned() } else { format!("{:x}", (1u64 << cpus) - 1) };
    if let Ok(queues) = std::fs::read_dir(iface.path().join("queues")) {
        for q in queues.flatten() {
            if q.file_name().to_string_lossy().starts_with("rx-") {
                let _ = std::fs::write(q.path().join("rps_cpus"), &mask);
            }
        }
    }
    Ok(())
}

const VIDIOC_S_FMT: libc::c_ulong = 0xC0D0_5605;
const BUF_TYPE_VIDEO_OUTPUT: u32 = 2;

/// A v4l2loopback device fed with the host camera's frames, which guest applications open as
/// a camera.
pub struct CameraSink {
    file: File,
}

impl CameraSink {
    /// The loopback device the installer creates ("VirtualCUBE Camera"), or any loopback.
    fn find() -> Option<std::path::PathBuf> {
        let mut found = None;
        for e in std::fs::read_dir("/sys/class/video4linux").ok()?.flatten() {
            let name = read(e.path().join("name"));
            let driver = std::fs::read_link(e.path().join("device/driver")).ok().and_then(|p| p.file_name()?.to_str().map(str::to_owned)).unwrap_or_default();
            if name.contains("VirtualCUBE") {
                return Some(Path::new("/dev").join(e.file_name()));
            }
            if driver.contains("v4l2loopback") || name.to_lowercase().contains("loopback") {
                found = Some(Path::new("/dev").join(e.file_name()));
            }
        }
        found
    }

    pub fn start(width: u32, height: u32, fourcc: u32, _fps: u32) -> io::Result<Self> {
        let path = Self::find().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no v4l2loopback device (install v4l2loopback)"))?;
        let file = std::fs::OpenOptions::new().write(true).open(&path)?;
        let mut fmt = [0u8; 208];
        let put = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_ne_bytes());
        put(&mut fmt, 0, BUF_TYPE_VIDEO_OUTPUT);
        put(&mut fmt, 8, width);
        put(&mut fmt, 12, height);
        put(&mut fmt, 16, fourcc);
        put(&mut fmt, 20, 1);
        let bpl = if fourcc == u32::from_le_bytes(*b"YUYV") { width * 2 } else { 0 };
        put(&mut fmt, 24, bpl);
        put(&mut fmt, 28, if bpl > 0 { bpl * height } else { width * height * 2 });
        // SAFETY: a v4l2_format, by size.
        if unsafe { libc::ioctl(file.as_raw_fd(), VIDIOC_S_FMT as _, fmt.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { file })
    }

    pub fn frame(&mut self, data: &[u8]) -> io::Result<()> {
        self.file.write_all(data)
    }
}

/// The session helper's view of the desktop.
pub struct Desktop {
    wayland: bool,
}

impl Desktop {
    pub fn new() -> Self {
        Self { wayland: std::env::var_os("WAYLAND_DISPLAY").is_some() }
    }

    fn run(&self, program: &str, args: &[&str], input: Option<&str>) -> io::Result<String> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        if let Some(text) = input {
            child.stdin.take().unwrap().write_all(text.as_bytes())?;
        }
        let out = child.wait_with_output()?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn clipboard_get(&self) -> Option<String> {
        let text = if self.wayland {
            self.run("wl-paste", &["--no-newline", "--type", "text/plain"], None)
        } else {
            self.run("xclip", &["-selection", "clipboard", "-o"], None)
        };
        text.ok()
    }

    pub fn clipboard_set(&self, text: &str) {
        let result = if self.wayland {
            // wl-copy forks to keep serving the selection.
            self.run("wl-copy", &["--type", "text/plain"], Some(text))
        } else {
            self.run("xclip", &["-selection", "clipboard", "-i"], Some(text))
        };
        if let Err(e) = result {
            log::warn!("clipboard: {e} (install wl-clipboard or xclip)");
        }
    }

    /// virtio-gpu announces the host window's size as the preferred mode; Wayland
    /// compositors follow it themselves, X11 needs `xrandr --auto`.
    pub fn resize(&self, _width: u32, _height: u32) {
        if !self.wayland
            && let Ok(out) = self.run("xrandr", &["--query"], None)
        {
            for line in out.lines().filter(|l| l.contains(" connected")) {
                if let Some(output) = line.split_whitespace().next() {
                    let _ = self.run("xrandr", &["--output", output, "--auto"], None);
                }
            }
        }
    }

    pub fn lock(&self) {
        let _ = Command::new("loginctl").arg("lock-session").status();
    }
}

impl Desktop {
    /// Input injection belongs with screen capture, which Linux guests do not use: their
    /// screen is QEMU's display, with QEMU's input devices.
    pub fn input(&self, _msg: &cube_protocol::Message<'_>) {}

    pub fn start_capture(&mut self, _max_fps: u32, _send: crate::session::Sender) {}

    pub fn stop_capture(&mut self) {}

    pub fn release(&mut self, _slot: u32) {}
}

/// The service's side of the session helpers: a Unix socket that each user's helper
/// connects to.
pub struct SessionServer {
    clients: std::sync::Arc<std::sync::Mutex<Vec<std::os::unix::net::UnixStream>>>,
    inbox: std::sync::mpsc::Receiver<Vec<u8>>,
}

impl SessionServer {
    pub fn bind() -> io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        let path = Path::new(SESSION_SOCKET);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let _ = std::fs::remove_file(path);
        let listener = std::os::unix::net::UnixListener::bind(path)?;
        // Any local user may run a helper: the guest's own users share its clipboard.
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666))?;
        let clients = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (tx, inbox) = std::sync::mpsc::channel();
        let list = clients.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let Ok(reader) = conn.try_clone() else { continue };
                list.lock().unwrap().push(conn);
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let mut reader = io::BufReader::new(reader);
                    while let Ok(Some(frame)) = crate::ipc::read_frame(&mut reader) {
                        if tx.send(frame).is_err() {
                            break;
                        }
                    }
                });
            }
        });
        Ok(Self { clients, inbox })
    }
}

impl crate::service::Sessions for SessionServer {
    fn send(&mut self, msg: &cube_protocol::Message<'_>) -> bool {
        let mut clients = self.clients.lock().unwrap();
        clients.retain_mut(|c| crate::ipc::write_message(c, msg).is_ok());
        !clients.is_empty()
    }

    fn drain(&mut self) -> Vec<Vec<u8>> {
        self.inbox.try_iter().collect()
    }
}

/// Connects a session helper to the service.
pub fn connect_service() -> io::Result<(Box<dyn io::Read + Send>, Box<dyn io::Write + Send>)> {
    let s = std::os::unix::net::UnixStream::connect(SESSION_SOCKET)?;
    Ok((Box::new(io::BufReader::new(s.try_clone()?)), Box::new(s)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn addresses_are_addresses() {
        let list = super::addresses();
        for a in list.split(',').filter(|a| !a.is_empty()) {
            assert!(a.parse::<std::net::IpAddr>().is_ok(), "{a}");
            assert_ne!(a, "127.0.0.1");
        }
    }
}
