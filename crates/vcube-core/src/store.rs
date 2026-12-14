//! Where virtual machines are kept: one directory per VM, named by its ID, holding `vm.toml`,
//! its disk images, UEFI variables and TPM state.

use crate::{Error, VmConfig};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

pub const CONFIG_FILE: &str = "vm.toml";
/// The configuration as it was before the last save that changed it.
pub const BACKUP_FILE: &str = "vm.toml.bak";

pub struct Store {
    root: PathBuf,
}

/// A VM in the store.
#[derive(Clone, Debug)]
pub struct Entry {
    pub dir: PathBuf,
    pub config: VmConfig,
}

/// Writes `bytes` to `path` so that a crash or a full disk leaves the old file or the new
/// one, never a mix: into a new file beside it, synced, renamed over it, and the directory
/// synced so the rename itself lasts.
fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().ok_or_else(|| Error::Invalid(format!("{} has no directory", path.display())))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(".{name}.{}.{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::Io { path: tmp, source: e });
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::Io { path: path.to_owned(), source: e });
    }
    // Some file systems cannot sync a directory; the file itself is safe by now.
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Creates `dir` (and its parents) if needed; a VM's own directory is private to the user,
/// since it holds its disks, UEFI variables and TPM state.
fn create_private_dir(dir: &Path) -> Result<(), Error> {
    if dir.is_dir() {
        return Ok(());
    }
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(Error::io(parent))?;
    }
    #[allow(unused_mut)]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(Error::Io { path: dir.to_owned(), source: e }),
        _ => Ok(()),
    }
}

impl Store {
    /// The store at `root`.
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The user's store: `$XDG_DATA_HOME/virtualcube/machines`.
    pub fn user() -> Result<Self, Error> {
        let data = dirs::data_dir().ok_or_else(|| Error::Missing("a home directory".into()))?;
        Ok(Self::at(data.join("virtualcube/machines")))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn dir_of(&self, id: Uuid) -> PathBuf {
        self.root.join(id.to_string())
    }

    /// Every VM, by name. A directory whose configuration cannot be read is logged and
    /// skipped, so one broken VM does not hide the others ([`Store::list_with_errors`] tells
    /// which).
    pub fn list(&self) -> Vec<Entry> {
        let (entries, errors) = self.list_with_errors();
        for (dir, err) in errors {
            log::warn!("skipping {}: {err}", dir.display());
        }
        entries
    }

    /// Every VM, by name, and the directories that have a `vm.toml` that cannot be used,
    /// with why: it does not parse or validate, or it belongs to another directory (a copy
    /// whose ID is the original's, which saving would write over the original).
    pub fn list_with_errors(&self) -> (Vec<Entry>, Vec<(PathBuf, Error)>) {
        let Ok(dirs) = std::fs::read_dir(&self.root) else { return (Vec::new(), Vec::new()) };
        let mut entries = Vec::new();
        let mut errors = Vec::new();
        for e in dirs.flatten() {
            let dir = e.path();
            let hidden = e.file_name().to_str().is_none_or(|n| n.starts_with('.'));
            if hidden || !dir.join(CONFIG_FILE).is_file() {
                continue;
            }
            match self.load_dir(&dir) {
                Ok(entry) if e.file_name().to_str() == Some(entry.config.id.to_string().as_str()) => entries.push(entry),
                Ok(entry) => errors.push((
                    dir,
                    Error::Invalid(format!("the directory of machine {} must be named {}: it is a copy, or was renamed", entry.config.name, entry.config.id)),
                )),
                Err(err) => errors.push((dir, err)),
            }
        }
        entries.sort_by_key(|e| e.config.name.to_lowercase());
        errors.sort_by(|a, b| a.0.cmp(&b.0));
        (entries, errors)
    }

    fn load_dir(&self, dir: &Path) -> Result<Entry, Error> {
        let path = dir.join(CONFIG_FILE);
        let text = std::fs::read_to_string(&path).map_err(Error::io(&path))?;
        Ok(Entry { dir: dir.to_owned(), config: VmConfig::from_toml(&text)? })
    }

    pub fn load(&self, id: Uuid) -> Result<Entry, Error> {
        self.load_dir(&self.dir_of(id))
    }

    /// Writes the configuration, creating the VM's directory if needed. The file is written
    /// beside, synced and renamed over the old one, so a crash leaves one or the other; the
    /// old one, when it differs, is kept as `vm.toml.bak`.
    pub fn save(&self, config: &VmConfig) -> Result<PathBuf, Error> {
        config.validate()?;
        let dir = self.dir_of(config.id);
        create_private_dir(&dir)?;
        let path = dir.join(CONFIG_FILE);
        let text = config.to_toml();
        match std::fs::read(&path) {
            Ok(old) if old == text.as_bytes() => return Ok(dir),
            Ok(old) => {
                if let Err(e) = write_atomically(&dir.join(BACKUP_FILE), &old) {
                    log::warn!("cannot keep the previous configuration: {e}");
                }
            }
            Err(_) => {}
        }
        write_atomically(&path, text.as_bytes())?;
        Ok(dir)
    }

    /// Removes a VM and everything in its directory. A VM directory that is a symbolic link
    /// loses the link only: what it points to is outside the store and stays.
    pub fn delete(&self, id: Uuid) -> Result<(), Error> {
        let dir = self.dir_of(id);
        let meta = std::fs::symlink_metadata(&dir).map_err(Error::io(&dir))?;
        if meta.file_type().is_symlink() {
            return std::fs::remove_file(&dir).map_err(Error::io(&dir));
        }
        if !meta.is_dir() {
            return Err(Error::Invalid(format!("{} is not a machine's directory", dir.display())));
        }
        // dir_of joins a UUID to the root, so the directory is always the root's own child;
        // remove_dir_all does not follow links inside it.
        debug_assert_eq!(dir.parent(), Some(self.root.as_path()));
        std::fs::remove_dir_all(&dir).map_err(Error::io(&dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GuestOs;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("vcube-store-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            Self(root)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn save_list_load_delete() {
        let s = Scratch::new("basic");
        let root = &s.0;
        let store = Store::at(root);
        assert!(store.list().is_empty());
        let b = VmConfig::new("b", GuestOs::Linux);
        let a = VmConfig::new("A", GuestOs::Windows);
        store.save(&b).unwrap();
        store.save(&a).unwrap();
        std::fs::create_dir_all(root.join("broken")).unwrap();
        std::fs::write(root.join("broken").join(CONFIG_FILE), "nonsense").unwrap();
        let names: Vec<String> = store.list().into_iter().map(|e| e.config.name).collect();
        assert_eq!(names, ["A", "b"]);
        let (entries, errors) = store.list_with_errors();
        assert_eq!(entries.len(), 2);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, root.join("broken"));
        assert_eq!(store.load(a.id).unwrap().config, a);
        store.delete(a.id).unwrap();
        assert_eq!(store.list().len(), 1);
        assert!(store.delete(a.id).is_err());
    }

    #[test]
    fn backups_and_no_leftovers() {
        let s = Scratch::new("backup");
        let store = Store::at(&s.0);
        let mut c = VmConfig::new("first", GuestOs::Linux);
        let dir = store.save(&c).unwrap();
        assert!(!dir.join(BACKUP_FILE).exists());
        let first = std::fs::read_to_string(dir.join(CONFIG_FILE)).unwrap();
        c.name = "second".into();
        store.save(&c).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(BACKUP_FILE)).unwrap(), first);
        // Saving the same again keeps the backup of the real previous version.
        store.save(&c).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(BACKUP_FILE)).unwrap(), first);
        let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert!(names.iter().all(|n| n == CONFIG_FILE || n == BACKUP_FILE), "{names:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn copies_are_reported() {
        let s = Scratch::new("copy");
        let store = Store::at(&s.0);
        let c = VmConfig::new("orig", GuestOs::Linux);
        let dir = store.save(&c).unwrap();
        std::fs::create_dir_all(s.0.join("copy")).unwrap();
        std::fs::copy(dir.join(CONFIG_FILE), s.0.join("copy").join(CONFIG_FILE)).unwrap();
        let (entries, errors) = store.list_with_errors();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].dir, dir);
        assert_eq!(errors.len(), 1);
        assert!(matches!(errors[0].1, Error::Invalid(_)));
    }

    #[cfg(unix)]
    #[test]
    fn delete_leaves_link_targets() {
        let s = Scratch::new("link");
        let outside = s.0.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("disk.qcow2"), "keep").unwrap();
        let store = Store::at(s.0.join("machines"));
        let c = VmConfig::new("linked", GuestOs::Linux);
        std::fs::create_dir_all(store.root()).unwrap();
        std::os::unix::fs::symlink(&outside, store.dir_of(c.id)).unwrap();
        store.save(&c).unwrap();
        assert_eq!(store.list().len(), 1);
        store.delete(c.id).unwrap();
        assert!(!store.dir_of(c.id).exists());
        assert!(outside.join("disk.qcow2").exists());
        assert!(outside.join(CONFIG_FILE).exists());
    }
}
