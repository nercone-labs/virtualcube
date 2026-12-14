//! The engine's own settings: `$XDG_CONFIG_HOME/virtualcube/engine.toml`. Every key is
//! optional.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Where machines are kept; `$XDG_DATA_HOME/virtualcube/machines` by default.
    pub machines_dir: Option<PathBuf>,
    /// The QEMU machines run with unless one needs what only another QEMU has.
    pub qemu: Option<PathBuf>,
    /// How long a guest may take to shut down when the engine stops (at logout) or a client
    /// waits for it, before it is turned off, in seconds. Windows often takes a minute, and
    /// longer while it installs updates.
    pub shutdown_timeout_s: u64,
    /// With `--idle-exit`, how long the engine waits with no client and no running machine
    /// before it exits, in seconds.
    pub idle_exit_s: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self { machines_dir: None, qemu: None, shutdown_timeout_s: 180, idle_exit_s: 30 }
    }
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        Some(vcube_api::paths::config_dir()?.join("engine.toml"))
    }

    /// The settings file, or the defaults when there is none. A file that cannot be read is
    /// reported and the defaults used.
    pub fn load() -> Self {
        let Some(path) = Self::path() else { return Self::default() };
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                log::warn!("{}: {e}; using the default settings", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn machines_dir(&self) -> Option<PathBuf> {
        self.machines_dir.clone().or_else(|| Some(vcube_api::paths::data_dir()?.join("machines")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        let s: Settings = toml::from_str("qemu = \"/opt/q/bin/qemu-system-x86_64\"\nshutdown_timeout_s = 5").unwrap();
        assert_eq!(s.shutdown_timeout_s, 5);
        assert_eq!(s.idle_exit_s, 30);
        assert!(toml::from_str::<Settings>("bogus = 1").is_err());
    }
}
