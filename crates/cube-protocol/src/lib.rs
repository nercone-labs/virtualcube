//! The CUBE protocol: how VirtualCUBE and its guest agents talk through the CUBE PCIe device.
//!
//! The device (see [`pci`]) has three BARs:
//!
//! - BAR0: a page of 32-bit registers ([`pci::reg`]): identification, feature negotiation,
//!   status, the interrupt status of legacy INTx, and the doorbell the guest writes to wake the
//!   host.
//! - BAR1: the MSI-X table and pending bit array.
//! - BAR2: shared memory, mapped straight into both the guest and the host process, with no
//!   copy in between. It begins with a [`layout::ShmHeader`], then holds two message rings
//!   ([`ring`]), one per direction, and a set of large surface slots for display and camera
//!   frames, which messages refer to by index.
//!
//! Messages ([`message::Message`]) are small, encoded little-endian without padding, and
//! borrow their strings and byte strings from the ring, so reading one allocates nothing.
//!
//! The crate is `no_std`: the Windows and Linux agents, the host, and a future kernel driver
//! share it.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(feature = "alloc")]
extern crate alloc;

pub mod keymap;
pub mod layout;
pub mod message;
pub mod pci;
pub mod ring;
mod wire;

pub use message::{DecodeError, Message};
pub use wire::EncodeError;

/// The version of the protocol. The major half must match on both sides; the minor half only
/// adds messages and features, which a side that does not know them ignores.
pub const PROTOCOL_VERSION: u32 = 1 << 16;

/// The major half of a protocol version.
pub const fn version_major(version: u32) -> u16 {
    (version >> 16) as u16
}

/// The minor half of a protocol version.
pub const fn version_minor(version: u32) -> u16 {
    version as u16
}

/// Whether two protocol versions can talk to each other.
pub const fn compatible(a: u32, b: u32) -> bool {
    version_major(a) == version_major(b)
}

/// Optional abilities a side announces in [`Message::Hello`] and the device's feature
/// registers. Both sides use the intersection.
pub mod features {
    /// Text and image clipboard sharing.
    pub const CLIPBOARD: u64 = 1 << 0;
    /// The guest can capture its own screen into surface slots (for passed-through GPUs).
    pub const DISPLAY_CAPTURE: u64 = 1 << 1;
    /// The guest can inject keyboard and pointer input it receives.
    pub const INPUT_INJECT: u64 = 1 << 2;
    /// The guest can show host camera frames as a camera device.
    pub const CAMERA: u64 = 1 << 3;
    /// The guest sets its clock from the host.
    pub const TIME_SYNC: u64 = 1 << 4;
    /// The guest tunes its virtio-net queues as the host asks.
    pub const NET_TUNING: u64 = 1 << 5;
    /// The guest reports its GPU APIs (Vulkan, OpenCL, HIP, Direct3D).
    pub const GPU_INFO: u64 = 1 << 6;
    /// The guest follows the host window's size.
    pub const DISPLAY_RESIZE: u64 = 1 << 7;
    /// The guest can shut down, reboot, suspend or lock on request.
    pub const POWER: u64 = 1 << 8;

    /// Every feature this version of the crate knows.
    pub const ALL: u64 = CLIPBOARD | DISPLAY_CAPTURE | INPUT_INJECT | CAMERA | TIME_SYNC | NET_TUNING | GPU_INFO | DISPLAY_RESIZE | POWER;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(version_major(PROTOCOL_VERSION), 1);
        assert!(compatible(PROTOCOL_VERSION, (1 << 16) | 7));
        assert!(!compatible(PROTOCOL_VERSION, 2 << 16));
    }
}
