//! The parts of VirtualCUBE that do not run anything: VM configurations and their store, the
//! host's hardware, and the QEMU command line of a VM.

pub mod adapt;
pub mod config;
pub mod host;
pub mod qemu;
pub mod store;

pub use config::VmConfig;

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

impl Error {
    pub(crate) fn io(path: impl Into<std::path::PathBuf>) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }
}
