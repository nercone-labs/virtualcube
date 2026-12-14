//! Running virtual machines: QEMU with KVM, and the parts VirtualCUBE adds beside it.
//!
//! - [`vfio_user`] and [`cube_device`]: the CUBE PCIe device, served from this process.
//! - [`qmp`]: QEMU's control protocol.
//! - [`rfb`] and [`display`]: QEMU's display over a local socket, and the screen the
//!   interface draws.
//! - [`camera`]: host cameras for the guest.
//! - [`process`]: child processes that end with VirtualCUBE.
//! - [`signal`]: change notification for the interface.
//! - [`machine`]: a running VM, which puts these together.
//! - [`helper`]: the privileged helper for VFIO and networking.

#![cfg(target_os = "linux")]

pub mod camera;
pub mod cube_device;
pub mod display;
pub mod helper;
pub mod machine;
pub mod process;
pub mod qmp;
pub mod rfb;
pub mod signal;
pub mod vfio_user;

pub use display::Display;
pub use machine::{Install, Machine, MachineEvent, RunState};
pub use signal::Signal;
