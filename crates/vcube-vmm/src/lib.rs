//! Running virtual machines: QEMU with KVM, and the parts VirtualCUBE adds beside it.
//!
//! - [`vfio_user`] and [`cube_device`]: the CUBE PCIe device, served from this process.
//! - [`qmp`]: QEMU's control protocol.
//! - [`rfb`]: QEMU's display, over a local socket.
//! - [`camera`]: host cameras for the guest.
//! - [`machine`]: a running VM, which puts these together.
//! - [`helper`]: the privileged helper for VFIO and networking.

#![cfg(target_os = "linux")]

pub mod camera;
pub mod cube_device;
pub mod helper;
pub mod machine;
pub mod qmp;
pub mod rfb;
pub mod vfio_user;

pub use machine::{Install, Machine, MachineEvent};
