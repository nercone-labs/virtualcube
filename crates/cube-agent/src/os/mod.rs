//! What the agent does differently on each operating system.

use cube_protocol::message::OsFamily;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

/// About the guest, for [`cube_protocol::Message::GuestInfo`].
#[derive(Clone, Debug, Default)]
pub struct GuestInfo {
    pub os: OsFamily,
    pub os_name: String,
    pub kernel: String,
    pub hostname: String,
    /// Addresses of the guest's interfaces, comma-separated.
    pub addresses: String,
}

/// The guest's GPU, for [`cube_protocol::Message::GpuInfo`].
#[derive(Clone, Debug, Default)]
pub struct GpuInfo {
    pub apis: u32,
    pub renderer: String,
    pub driver: String,
}
