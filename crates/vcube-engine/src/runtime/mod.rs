//! A running virtual machine and the parts it is made of.
//!
//! - [`machine`]: QEMU, its sidecars, the CUBE device, the display, and the controls.
//! - [`vfio_user`] and [`cube_device`]: the CUBE PCIe device, served from the engine.
//! - [`qmp`]: QEMU's control protocol.
//! - [`rfb`] and [`display`]: QEMU's display over a local socket, and the screen.
//! - [`screen`]: the screen in shared memory, for clients.
//! - [`camera`]: host cameras for the guest.
//! - [`process`]: child processes that end with the engine.
//! - [`signal`]: change notification.
//! - [`helper`]: the privileged helper for VFIO.

pub mod camera;
pub mod cube_device;
pub mod display;
pub mod helper;
pub mod machine;
pub mod process;
pub mod qmp;
pub mod rfb;
pub mod screen;
pub mod signal;
pub mod vfio_user;

pub use display::Display;
pub use machine::{Machine, MachineEvent, RunState};
pub use signal::Signal;
