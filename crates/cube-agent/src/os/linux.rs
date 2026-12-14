//! Linux: systemd, sysfs, v4l2loopback, and the desktop's own tools for the session.

use super::{GpuInfo, GuestInfo};
use crate::link::Transport;
use cube_protocol::features;
use cube_protocol::message::{OsFamily, PowerAction, gpu_api};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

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

/// Moves the clock by `delta_nanos` gradually (adjtime: about 0.5 ms a second), so time
/// never jumps, nor runs backwards.
pub fn slew_time(delta_nanos: i64) -> io::Result<()> {
    let micros = delta_nanos / 1_000;
    let tv = libc::timeval { tv_sec: micros.div_euclid(1_000_000) as _, tv_usec: micros.rem_euclid(1_000_000) as _ };
    // SAFETY: a valid timeval; the old adjustment is not asked for.
    if unsafe { libc::adjtime(&tv, std::ptr::null_mut()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn power(action: PowerAction) -> io::Result<()> {
    let verb = match action {
        PowerAction::Shutdown => "poweroff",
        PowerAction::Reboot => "reboot",
        PowerAction::Suspend => "suspend",
        PowerAction::LockScreen => {
            let status = Command::new("loginctl").arg("lock-sessions").status()?;
            return if status.success() { Ok(()) } else { Err(io::Error::other("loginctl lock-sessions failed")) };
        }
    };
    if Command::new("systemctl").arg(verb).status().is_ok_and(|s| s.success()) {
        return Ok(());
    }
    // Without systemd (OpenRC, busybox): the classic commands, then the system call.
    let classic = match action {
        PowerAction::Shutdown => "poweroff",
        PowerAction::Reboot => "reboot",
        _ => {
            // The kernel's own suspend, as `systemctl suspend` would end up doing.
            return std::fs::write("/sys/power/state", "mem").map_err(|e| io::Error::new(e.kind(), format!("suspend: {e}")));
        }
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

/// A CPU mask for `cpus` CPUs as sysfs writes it: 32-bit hex words, most significant first,
/// separated by commas.
fn cpu_mask(cpus: usize) -> String {
    let cpus = cpus.max(1);
    let words = cpus.div_ceil(32);
    (0..words)
        .rev()
        .map(|w| {
            let bits = (cpus - w * 32).min(32);
            let word = if bits == 32 { u32::MAX } else { (1u32 << bits) - 1 };
            format!("{word:08x}")
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Spreads the interface with `mac` over `queues` queue pairs, as many as the host gave it.
pub fn net_tune(mac: [u8; 6], queues: u32) -> io::Result<()> {
    let want = mac.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":");
    let iface = std::fs::read_dir("/sys/class/net")?
        .flatten()
        .find(|e| read(e.path().join("address")) == want)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no interface with {want}")))?;
    let name = iface.file_name().to_string_lossy().into_owned();
    let queues = queues.clamp(1, 256);
    let status = Command::new("ethtool").args(["-L", &name, "combined", &queues.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    if !status.success() {
        return Err(io::Error::other(format!("ethtool -L {name} combined {queues} failed")));
    }
    // Spread receive work over the CPUs that take each queue's interrupts.
    let mask = cpu_mask(std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1));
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
        // The sizes come from the host: one that does not fit the fields is refused.
        let bad_size = || io::Error::new(io::ErrorKind::InvalidInput, format!("a {width}x{height} camera frame is too large"));
        let bpl = if fourcc == u32::from_le_bytes(*b"YUYV") { width.checked_mul(2).ok_or_else(bad_size)? } else { 0 };
        let image_size = if bpl > 0 { bpl.checked_mul(height) } else { width.checked_mul(height).and_then(|n| n.checked_mul(2)) }.ok_or_else(bad_size)?;
        let file = std::fs::OpenOptions::new().write(true).open(&path)?;
        // struct v4l2_format: the buffer type, then (at 8) struct v4l2_pix_format.
        let mut fmt = [0u8; 208];
        let put = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_ne_bytes());
        put(&mut fmt, 0, BUF_TYPE_VIDEO_OUTPUT);
        put(&mut fmt, 8, width);
        put(&mut fmt, 12, height);
        put(&mut fmt, 16, fourcc);
        put(&mut fmt, 20, 1); // V4L2_FIELD_NONE
        put(&mut fmt, 24, bpl);
        put(&mut fmt, 28, image_size);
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

/// How long a desktop tool (wl-paste, xclip, xrandr) may take.
const TOOL_TIMEOUT: Duration = Duration::from_secs(3);

/// Waits for `child` up to `timeout`, then kills it.
fn wait_timeout(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    let end = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Reads `r` to its end, at most `limit` bytes (more is an error), until `deadline`. Polls
/// rather than blocks, so a tool that hangs, or leaves a process behind that holds its output
/// open, cannot hold the caller.
fn read_until(r: &mut (impl Read + AsRawFd), limit: usize, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 16 << 10];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"));
        }
        let mut pfd = libc::pollfd { fd: r.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let millis = left.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32;
        // SAFETY: one pollfd.
        match unsafe { libc::poll(&mut pfd, 1, millis) } {
            n if n < 0 => {
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(e);
                }
            }
            0 => {}
            // Readable, or hung up (a read then returns what is left, then the end).
            _ => match r.read(&mut buf) {
                Ok(0) => return Ok(out),
                Ok(n) => {
                    out.extend_from_slice(&buf[..n]);
                    if out.len() > limit {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("printed more than {limit} bytes")));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            },
        }
    }
}

impl Desktop {
    pub fn new() -> Self {
        Self { wayland: std::env::var_os("WAYLAND_DISPLAY").is_some() }
    }

    /// Runs a tool and returns what it printed (at most `limit` bytes; more is an error), or
    /// an error when it fails or hangs.
    fn output(&self, program: &str, args: &[&str], limit: usize) -> io::Result<String> {
        let mut child = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let deadline = Instant::now() + TOOL_TIMEOUT;
        let out = match child.stdout.take() {
            Some(mut stdout) => read_until(&mut stdout, limit, deadline),
            None => Err(io::Error::other("no stdout")),
        };
        let out = match out {
            Ok(out) => out,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(e.kind(), format!("{program}: {e}")));
            }
        };
        // It closed its output, so it is ending: a moment to do so even at the deadline.
        let status = wait_timeout(&mut child, deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(100)))?;
        if !status.success() {
            return Err(io::Error::other(format!("{program} failed ({status})")));
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// Runs a tool with `input` on its standard input.
    fn feed(&self, program: &str, args: &[&str], input: &str) -> io::Result<()> {
        // Its output is not piped: wl-copy and xclip leave a process behind that serves the
        // selection, which would keep the pipe open.
        let mut child = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            let input = input.to_owned();
            // A tool that does not read must not hold this thread.
            std::thread::spawn(move || {
                let _ = stdin.write_all(input.as_bytes());
            });
        }
        let status = wait_timeout(&mut child, TOOL_TIMEOUT)?;
        if status.success() { Ok(()) } else { Err(io::Error::other(format!("{program} failed ({status})"))) }
    }

    pub fn clipboard_get(&mut self) -> Option<String> {
        // A little more than the host takes, so that larger text is seen to be larger.
        let limit = crate::ipc::MAX_CLIPBOARD_TEXT * 4;
        let text = if self.wayland {
            self.output("wl-paste", &["--no-newline", "--type", "text/plain"], limit)
        } else {
            self.output("xclip", &["-selection", "clipboard", "-o"], limit)
        };
        text.ok()
    }

    pub fn clipboard_set(&mut self, text: &str) {
        let result =
            if self.wayland { self.feed("wl-copy", &["--type", "text/plain"], text) } else { self.feed("xclip", &["-selection", "clipboard", "-i"], text) };
        if let Err(e) = result {
            log::warn!("clipboard: {e} (install wl-clipboard or xclip)");
        }
    }

    /// virtio-gpu announces the host window's size as the preferred mode; Wayland
    /// compositors follow it themselves, X11 needs `xrandr --auto`.
    pub fn resize(&mut self, _width: u32, _height: u32) {
        if !self.wayland
            && let Ok(out) = self.output("xrandr", &["--query"], 1 << 20)
        {
            for line in out.lines().filter(|l| l.contains(" connected")) {
                if let Some(output) = line.split_whitespace().next() {
                    let _ = self.output("xrandr", &["--output", output, "--auto"], 1 << 16);
                }
            }
        }
    }

    pub fn lock(&mut self) {
        let _ = Command::new("loginctl").arg("lock-session").status();
    }

    /// Input injection belongs with screen capture, which Linux guests do not use: their
    /// screen is QEMU's display, with QEMU's input devices.
    pub fn input(&mut self, _msg: &cube_protocol::Message<'_>) {}

    pub fn release_input(&mut self) {}

    pub fn start_capture(&mut self, _max_fps: u32, _send: crate::session::Sender) {}

    pub fn stop_capture(&mut self) {}

    pub fn release(&mut self, _slot: u32) {}
}

/// The most session helpers connected at once: one per logged-in user is plenty.
const MAX_SESSIONS: usize = 32;

/// A connected session helper: the stream the service writes to, and whether its reader
/// still runs.
struct Client {
    stream: UnixStream,
    alive: Arc<AtomicBool>,
}

/// The service's side of the session helpers: a Unix socket that each user's helper
/// connects to.
pub struct SessionServer {
    clients: Arc<Mutex<Vec<Client>>>,
    inbox: mpsc::Receiver<Vec<u8>>,
}

impl SessionServer {
    pub fn bind() -> io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        let path = Path::new(SESSION_SOCKET);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path)?;
        // Any local user may run a helper: the guest's own users share its clipboard. What a
        // helper may send on to the host is limited (crate::ipc::from_session).
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666))?;
        let clients: Arc<Mutex<Vec<Client>>> = Arc::new(Mutex::new(Vec::new()));
        // Bounded: a helper that sends faster than the host reads waits, rather than the
        // service's memory growing.
        let (tx, inbox) = mpsc::sync_channel(256);
        let list = clients.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let conn = match conn {
                    Ok(conn) => conn,
                    Err(e) => {
                        // Out of file descriptors, say: wait rather than spin.
                        log::warn!("session socket: {e}");
                        std::thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                };
                let mut clients = crate::session::lock(&list);
                clients.retain(|c| c.alive.load(Ordering::SeqCst));
                if clients.len() >= MAX_SESSIONS {
                    log::warn!("too many session helpers; refusing one");
                    continue;
                }
                // A helper that stops reading must not hold the service.
                let _ = conn.set_write_timeout(Some(Duration::from_millis(500)));
                let Ok(reader) = conn.try_clone() else { continue };
                let alive = Arc::new(AtomicBool::new(true));
                clients.push(Client { stream: conn, alive: alive.clone() });
                drop(clients);
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let mut reader = io::BufReader::new(reader);
                    while let Ok(Some(frame)) = crate::ipc::read_frame(&mut reader) {
                        if tx.send(frame).is_err() {
                            break;
                        }
                    }
                    // The helper went away or sent garbage: forget it.
                    alive.store(false, Ordering::SeqCst);
                    let _ = reader.get_ref().shutdown(std::net::Shutdown::Both);
                });
            }
        });
        Ok(Self { clients, inbox })
    }
}

impl crate::service::Sessions for SessionServer {
    fn send(&mut self, msg: &cube_protocol::Message<'_>) -> bool {
        let Ok(frame) = crate::ipc::frame(msg) else { return false };
        let mut clients = crate::session::lock(&self.clients);
        clients.retain_mut(|c| {
            let ok = c.alive.load(Ordering::SeqCst) && c.stream.write_all(&frame).is_ok();
            if !ok {
                // Part of a frame may have gone out: hang up, and the helper reconnects.
                let _ = c.stream.shutdown(std::net::Shutdown::Both);
            }
            ok
        });
        !clients.is_empty()
    }

    fn drain(&mut self) -> Vec<Vec<u8>> {
        self.inbox.try_iter().collect()
    }
}

/// Connects a session helper to the service.
pub fn connect_service() -> io::Result<(Box<dyn io::Read + Send>, Box<dyn io::Write + Send>)> {
    let s = UnixStream::connect(SESSION_SOCKET)?;
    Ok((Box::new(io::BufReader::new(s.try_clone()?)), Box::new(s)))
}

/// Whether this machine has a CUBE device (for `cube-agent probe`).
pub fn probe() -> bool {
    crate::transport::linux::find_device().is_some()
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

    #[test]
    fn tool_output() {
        let d = super::Desktop { wayland: false };
        assert_eq!(d.output("sh", &["-c", "printf hello"], 5).unwrap(), "hello");
        assert_eq!(d.output("sh", &["-c", "printf hello"], 4).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        assert!(d.output("sh", &["-c", "exit 3"], 5).is_err());
        assert!(d.output("/nonexistent/tool", &[], 5).is_err());
    }

    #[test]
    fn cpu_masks() {
        assert_eq!(super::cpu_mask(1), "00000001");
        assert_eq!(super::cpu_mask(4), "0000000f");
        assert_eq!(super::cpu_mask(32), "ffffffff");
        assert_eq!(super::cpu_mask(33), "00000001,ffffffff");
        assert_eq!(super::cpu_mask(64), "ffffffff,ffffffff");
    }
}
