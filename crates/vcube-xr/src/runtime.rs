//! The active OpenXR runtime, found the way the OpenXR loader finds it on Linux, so the
//! application can say which runtime a headset would use (or that none is set up) before
//! it starts a session.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The runtime the OpenXR loader would load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeInfo {
    /// `runtime.name` from the manifest, or the manifest's file name without its extension.
    pub name: String,
    /// The manifest (`active_runtime.json` or the file `XR_RUNTIME_JSON` names).
    pub manifest: PathBuf,
    /// The runtime's library: resolved against the manifest's directory when the manifest
    /// gives a relative path, left as it is when it gives a bare name for the dynamic
    /// loader to search.
    pub library: PathBuf,
}

/// The active runtime of this process's environment.
pub fn active_runtime() -> Option<RuntimeInfo> {
    find_runtime(&|name| std::env::var_os(name))
}

/// The active runtime for the environment that `env` reads.
///
/// The loader's order: `XR_RUNTIME_JSON`; then `openxr/1/active_runtime.<arch>.json`, then
/// `openxr/1/active_runtime.json`, in `$XDG_CONFIG_HOME` (default `~/.config`), each of
/// `$XDG_CONFIG_DIRS` (default `/etc/xdg`), and `/etc`. The first manifest that exists is
/// the active one, even if it cannot be read: the loader would not look further either.
pub fn find_runtime(env: &dyn Fn(&str) -> Option<OsString>) -> Option<RuntimeInfo> {
    let set = |name: &str| env(name).filter(|v| !v.is_empty());
    if let Some(path) = set("XR_RUNTIME_JSON") {
        return read_manifest(Path::new(&path));
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    match set("XDG_CONFIG_HOME") {
        Some(dir) => dirs.push(dir.into()),
        None => dirs.extend(set("HOME").map(|home| PathBuf::from(home).join(".config"))),
    }
    let config_dirs = set("XDG_CONFIG_DIRS").unwrap_or_else(|| "/etc/xdg".into());
    dirs.extend(std::env::split_paths(&config_dirs).filter(|d| !d.as_os_str().is_empty()));
    dirs.push("/etc".into());
    let names = [format!("active_runtime.{}.json", std::env::consts::ARCH), "active_runtime.json".to_owned()];
    dirs.iter().flat_map(|dir| names.iter().map(move |name| dir.join("openxr/1").join(name))).find(|path| path.exists()).and_then(|path| read_manifest(&path))
}

/// Reads a runtime manifest (`{"runtime": {"name": ..., "library_path": ...}}`).
pub fn read_manifest(path: &Path) -> Option<RuntimeInfo> {
    let text = std::fs::read_to_string(path).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let runtime = json.get("runtime")?;
    let library = PathBuf::from(runtime.get("library_path")?.as_str()?);
    // A path with a directory in it is relative to the manifest; a bare file name is for
    // the dynamic loader's search path.
    let library =
        if library.is_relative() && library.components().count() > 1 { path.parent().map(|dir| dir.join(&library)).unwrap_or(library) } else { library };
    let name = runtime
        .get("name")
        .and_then(|n| n.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    Some(RuntimeInfo { name, manifest: path.to_owned(), library })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("vcube-xr-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn manifest(&self, rel: &str, body: &str) -> PathBuf {
            let path = self.0.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, body).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn env(vars: &[(&str, &Path)]) -> impl Fn(&str) -> Option<OsString> + use<> {
        let map: HashMap<String, OsString> = vars.iter().map(|(k, v)| (k.to_string(), v.as_os_str().to_owned())).collect();
        move |name| map.get(name).cloned()
    }

    const MONADO: &str = r#"{"file_format_version": "1.0.0", "runtime": {"name": "Monado", "library_path": "../../../lib/libopenxr_monado.so"}}"#;

    #[test]
    fn explicit_manifest_wins() {
        let s = Scratch::new("explicit");
        let explicit = s.manifest("x/runtime.json", r#"{"runtime": {"library_path": "libfoo.so"}}"#);
        s.manifest("home/openxr/1/active_runtime.json", MONADO);
        let found = find_runtime(&env(&[("XR_RUNTIME_JSON", &explicit), ("XDG_CONFIG_HOME", &s.0.join("home"))])).unwrap();
        assert_eq!(found.name, "runtime");
        assert_eq!(found.library, PathBuf::from("libfoo.so"));
        assert_eq!(found.manifest, explicit);
    }

    #[test]
    fn search_order_and_relative_library() {
        let s = Scratch::new("order");
        let system = s.manifest("sys1/openxr/1/active_runtime.json", MONADO);
        let config_dirs = std::env::join_paths([s.0.join("missing"), s.0.join("sys1")]).unwrap();
        let config_dirs = PathBuf::from(config_dirs);
        let e = env(&[("XDG_CONFIG_HOME", &s.0.join("home")), ("XDG_CONFIG_DIRS", &config_dirs)]);
        let found = find_runtime(&e).unwrap();
        assert_eq!(found.name, "Monado");
        assert_eq!(found.manifest, system);
        assert_eq!(found.library, s.0.join("sys1/openxr/1/../../../lib/libopenxr_monado.so"));

        // The user's own manifest comes first, and an architecture-specific one before it.
        s.manifest("home/openxr/1/active_runtime.json", r#"{"runtime": {"name": "User", "library_path": "/opt/user.so"}}"#);
        assert_eq!(find_runtime(&e).unwrap().name, "User");
        let arch = format!("home/openxr/1/active_runtime.{}.json", std::env::consts::ARCH);
        s.manifest(&arch, r#"{"runtime": {"name": "Arch", "library_path": "/opt/arch.so"}}"#);
        assert_eq!(find_runtime(&e).unwrap().name, "Arch");
    }

    #[test]
    fn home_default_and_nothing_found() {
        let s = Scratch::new("home");
        let e = env(&[("HOME", &s.0), ("XDG_CONFIG_DIRS", &s.0.join("none"))]);
        // /etc/openxr/1 may exist on the machine running the test; only check what this
        // directory decides.
        if let Some(found) = find_runtime(&e) {
            assert!(!found.manifest.starts_with(&s.0));
        }
        s.manifest(".config/openxr/1/active_runtime.json", MONADO);
        assert_eq!(find_runtime(&e).unwrap().name, "Monado");
        let broken = s.manifest("broken.json", "{");
        assert!(read_manifest(&broken).is_none());
    }
}
