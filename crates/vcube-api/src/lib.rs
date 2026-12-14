//! What VirtualCUBE's engine and its clients (the command line, the window) share: the
//! configuration of a machine, the messages of the engine's API, and a client for it.
//!
//! - [`config`]: a machine's `vm.toml`.
//! - [`protocol`]: requests, answers and events, as JSON over a Unix socket.
//! - [`client`]: a blocking client that starts the engine when needed.
//! - [`paths`]: where the engine keeps its socket, machines and logs.
//! - [`keys`]: key names and Linux key codes.

pub mod config;
pub mod keys;
pub mod paths;
pub mod protocol;

#[cfg(unix)]
pub mod client;

pub use config::VmConfig;
pub use protocol::*;
