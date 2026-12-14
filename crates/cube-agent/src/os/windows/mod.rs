//! Windows: a LocalSystem service, a helper in the console session, DXGI and Win32.

mod capture;
mod desktop;
mod service;

pub use desktop::Desktop;
pub use service::{install_service, run_service, uninstall_service};

use super::{GpuInfo, GuestInfo};
use crate::link::Transport;
use cube_protocol::features;
use cube_protocol::message::{OsFamily, PowerAction, gpu_api};
use std::io;
use windows::Win32::Foundation::{CloseHandle, ERROR_BUFFER_OVERFLOW, FILETIME, HANDLE, LUID, SYSTEMTIME};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME, SE_SYSTEMTIME_NAME, TOKEN_ADJUST_PRIVILEGES,
    TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW, GetSystemDirectoryW, SetSystemTime};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Time::FileTimeToSystemTime;
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// What the Windows agent can do.
pub const FEATURES: u64 = features::CLIPBOARD
    | features::TIME_SYNC
    | features::GPU_INFO
    | features::DISPLAY_RESIZE
    | features::POWER
    | features::DISPLAY_CAPTURE
    | features::INPUT_INJECT;

pub fn open_transport() -> io::Result<Box<dyn Transport>> {
    Ok(Box::new(crate::transport::windows::WindowsTransport::open()?))
}

fn wide_to_string(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

fn registry_string(key: &str, value: &str) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: the buffer and its size in bytes.
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    }
    .ok()
    .ok()?;
    Some(wide_to_string(&buf))
}

fn addresses() -> String {
    let mut out = Vec::new();
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    // u64s, so the buffer is aligned for the structures. Adapters can come and go between the
    // call that says how much room they need and the next, so the size is asked a few times.
    let mut buf = vec![0u64; 2048];
    let mut found = false;
    for _ in 0..3 {
        let mut size = (buf.len() * 8) as u32;
        // SAFETY: the buffer is `size` bytes.
        let r = unsafe { GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr().cast()), &mut size) };
        if r == ERROR_BUFFER_OVERFLOW.0 {
            buf = vec![0u64; (size as usize).div_ceil(8)];
            continue;
        }
        found = r == 0;
        break;
    }
    if !found {
        return String::new();
    }
    // SAFETY: GetAdaptersAddresses filled the buffer with a list of adapters (each pointer
    // null or pointing into the buffer), which lives until the end of the function.
    unsafe {
        let mut adapter = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !adapter.is_null() {
            let mut unicast = (*adapter).FirstUnicastAddress;
            while !unicast.is_null() {
                let sa = (*unicast).Address.lpSockaddr;
                if !sa.is_null() {
                    if (*sa).sa_family == AF_INET {
                        let a = &*(sa as *const SOCKADDR_IN);
                        let ip = std::net::Ipv4Addr::from(u32::from_be(a.sin_addr.S_un.S_addr));
                        if !ip.is_loopback() && !ip.is_link_local() {
                            out.push(ip.to_string());
                        }
                    } else if (*sa).sa_family == AF_INET6 {
                        let a = &*(sa as *const SOCKADDR_IN6);
                        let ip = std::net::Ipv6Addr::from(a.sin6_addr.u.Byte);
                        if !ip.is_loopback() && ip.segments()[0] & 0xffc0 != 0xfe80 {
                            out.push(ip.to_string());
                        }
                    }
                }
                unicast = (*unicast).Next;
            }
            adapter = (*adapter).Next;
        }
    }
    out.join(",")
}

pub fn guest_info() -> GuestInfo {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let product = registry_string(KEY, "ProductName").unwrap_or_else(|| "Windows".into());
    let build: u32 = registry_string(KEY, "CurrentBuild").and_then(|b| b.parse().ok()).unwrap_or(0);
    // Windows 11 still says "Windows 10" in ProductName; the build tells.
    let product = if build >= 22000 { product.replace("Windows 10", "Windows 11") } else { product };
    let display = registry_string(KEY, "DisplayVersion").map(|v| format!(" {v}")).unwrap_or_default();
    let mut name = [0u16; 256];
    let mut len = name.len() as u32;
    // SAFETY: the buffer and its length in characters.
    let hostname =
        unsafe { GetComputerNameExW(ComputerNameDnsHostname, Some(PWSTR(name.as_mut_ptr())), &mut len) }.map(|_| wide_to_string(&name)).unwrap_or_default();
    GuestInfo { os: OsFamily::Windows, os_name: format!("{product}{display}"), kernel: format!("10.0.{build}"), hostname, addresses: addresses() }
}

fn system_dll(name: &str) -> bool {
    let mut dir = [0u16; 260];
    // SAFETY: the buffer.
    let n = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
    // Zero on failure; larger than the buffer when it is too small (the size it needs).
    let Some(dir) = dir.get(..n).filter(|d| !d.is_empty()) else { return false };
    let dir = String::from_utf16_lossy(dir);
    if name.contains('*') {
        let prefix = name.trim_end_matches('*');
        std::fs::read_dir(&dir).map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().to_lowercase().starts_with(prefix))).unwrap_or(false)
    } else {
        std::path::Path::new(&dir).join(name).exists()
    }
}

pub fn gpu_info() -> GpuInfo {
    let mut renderer = String::new();
    let mut hardware = false;
    // SAFETY: COM calls on a factory owned here.
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut i = 0;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(desc) = adapter.GetDesc1() else { continue };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let name = wide_to_string(&desc.Description);
                if name.contains("Basic Render") || name.contains("Basic Display") {
                    continue;
                }
                hardware = true;
                if renderer.is_empty() {
                    renderer = name;
                }
            }
        }
    }
    let mut apis = 0;
    if hardware {
        apis |= gpu_api::DIRECT3D11 | gpu_api::DIRECT3D12 | gpu_api::OPENGL;
    }
    if system_dll("vulkan-1.dll") && hardware {
        apis |= gpu_api::VULKAN;
    }
    if system_dll("opencl.dll") {
        apis |= gpu_api::OPENCL;
    }
    if system_dll("amdhip64*") {
        apis |= gpu_api::HIP;
    }
    if system_dll("nvcuda.dll") {
        apis |= gpu_api::CUDA;
    }
    GpuInfo { apis, renderer, driver: String::new() }
}

pub fn set_time(unix_nanos: i64) -> io::Result<()> {
    // FILETIME counts 100 ns from 1601. The service only passes times between 2024 and 2200.
    let ticks = u64::try_from(unix_nanos / 100 + 116_444_736_000_000_000).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "time before 1601"))?;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut st = SYSTEMTIME::default();
    enable_privilege(SE_SYSTEMTIME_NAME);
    // SAFETY: valid structures.
    unsafe {
        FileTimeToSystemTime(&ft, &mut st).map_err(|e| io::Error::other(e.to_string()))?;
        SetSystemTime(&st).map_err(|e| io::Error::other(e.to_string()))
    }
}

/// Slewing the clock (SetSystemTimeAdjustment) would fight the Windows Time service; small
/// differences are left to it.
pub fn slew_time(_delta_nanos: i64) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "the Windows Time service slews the clock"))
}

/// Enables a privilege the service's token holds but may have disabled (LocalSystem has
/// SeShutdownPrivilege, for one, disabled until asked for). Failures are left to the call
/// that needs the privilege to report.
fn enable_privilege(name: PCWSTR) {
    // SAFETY: the token is opened and closed here; the structures are initialized.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return;
        }
        let mut luid = LUID::default();
        if LookupPrivilegeValueW(PCWSTR::null(), name, &mut luid).is_ok() {
            let privileges = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
            let _ = AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None);
        }
        let _ = CloseHandle(token);
    }
}

pub fn power(action: PowerAction) -> io::Result<()> {
    let args: &[&str] = match action {
        PowerAction::Shutdown => &["/s", "/t", "0", "/d", "p:0:0"],
        PowerAction::Reboot => &["/r", "/t", "0", "/d", "p:0:0"],
        PowerAction::Suspend => {
            enable_privilege(SE_SHUTDOWN_NAME);
            // SAFETY: plain call.
            return if unsafe { SetSuspendState(0, 0, 0) } != 0 { Ok(()) } else { Err(io::Error::last_os_error()) };
        }
        // The session helper locks the console; without one there is nothing to lock.
        PowerAction::LockScreen => return Ok(()),
    };
    let status = std::process::Command::new("shutdown.exe").args(args).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("shutdown.exe failed ({status})"))) }
}

/// Whether this machine has a CUBE device with its driver (for `cube-agent probe`).
pub fn probe() -> bool {
    crate::transport::windows::WindowsTransport::open().is_ok()
}

/// The virtio-net driver (NetKVM) spreads its queues with RSS by itself.
pub fn net_tune(_mac: [u8; 6], _queues: u32) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "NetKVM uses RSS on its own"))
}

/// Windows has no loopback camera driver the agent can feed; pass the camera through as
/// USB for Windows guests.
pub struct CameraSink;

impl CameraSink {
    pub fn start(_width: u32, _height: u32, _fourcc: u32, _fps: u32) -> io::Result<Self> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "camera bridging is not available on Windows guests; pass the camera through as a USB device"))
    }

    pub fn frame(&mut self, _data: &[u8]) -> io::Result<()> {
        Ok(())
    }
}

/// A wide, NUL-terminated copy of `s`.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[allow(dead_code)]
pub(crate) fn pcwstr(w: &[u16]) -> PCWSTR {
    PCWSTR(w.as_ptr())
}
