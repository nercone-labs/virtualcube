//! Where the engine keeps its socket, machines and logs.

use std::path::PathBuf;

/// `$XDG_RUNTIME_DIR/virtualcube`, or, without a runtime directory, `/tmp/vcube-<uid>`: a
/// directory only this user can enter. The engine's socket and the machines' sockets are
/// here.
pub fn runtime_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("VCUBE_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    match dirs::runtime_dir() {
        Some(dir) => dir.join("virtualcube"),
        None => private_tmp(),
    }
}

/// `/tmp/vcube-<uid>`.
pub fn private_tmp() -> PathBuf {
    #[cfg(unix)]
    {
        // SAFETY: getuid cannot fail.
        let uid = unsafe { libc::getuid() };
        PathBuf::from(format!("/tmp/vcube-{uid}"))
    }
    #[cfg(not(unix))]
    {
        std::env::temp_dir().join("vcube")
    }
}

/// The engine's socket: `$VCUBE_SOCKET`, else `engine.sock` in [`runtime_dir`].
pub fn socket_path() -> PathBuf {
    match std::env::var_os("VCUBE_SOCKET").filter(|s| !s.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => runtime_dir().join("engine.sock"),
    }
}

/// `$XDG_DATA_HOME/virtualcube`: the machines, in `machines/`.
pub fn data_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("virtualcube"))
}

/// `$XDG_STATE_HOME/virtualcube`: the engine's log.
pub fn state_dir() -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(|| Some(dirs::home_dir()?.join(".local/state")))?.join("virtualcube"))
}

/// `$XDG_CONFIG_HOME/virtualcube`: the engine's settings, `engine.toml`.
pub fn config_dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("virtualcube"))
}

/// `$XDG_CACHE_HOME/virtualcube`: what was found out about QEMU builds.
pub fn cache_dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("virtualcube"))
}
