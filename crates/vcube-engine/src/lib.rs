//! VirtualCUBE's engine: everything that runs virtual machines, without a user interface.
//!
//! - [`config`] (from `vcube-api`) and [`store`]: machines and where they are kept.
//! - [`host`]: the host's hardware and software, every QEMU on it and what each can do.
//! - [`deps`]: what to install for a part the host lacks.
//! - [`adapt`]: fitting a machine to the host it starts on.
//! - [`qemu`]: a machine's QEMU command line.
//! - [`images`]: disk images (create, inspect, resize, snapshots, clones).
//! - [`runtime`]: a running machine: QEMU and its helpers, the CUBE device, the display.
//! - [`engine`]: the machines of a user, as the API sees them.

#![cfg(target_os = "linux")]

pub mod adapt;
pub mod deps;
pub mod engine;
pub mod host;
pub mod images;
pub mod qemu;
pub mod runtime;
pub mod settings;
pub mod store;

pub use vcube_api::config;
pub use vcube_api::config::VmConfig;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid configuration: {0}")]
    Invalid(String),
    #[error("cannot read configuration: {0}")]
    Parse(String),
    #[error("missing {0}")]
    Missing(String),
    #[error("{path}: {source}")]
    Io { path: std::path::PathBuf, source: std::io::Error },
}

impl From<vcube_api::config::ConfigError> for Error {
    fn from(e: vcube_api::config::ConfigError) -> Self {
        match e {
            vcube_api::config::ConfigError::Invalid(s) => Self::Invalid(s),
            vcube_api::config::ConfigError::Parse(s) => Self::Parse(s),
        }
    }
}

impl Error {
    pub(crate) fn io(path: impl Into<std::path::PathBuf>) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }
}
