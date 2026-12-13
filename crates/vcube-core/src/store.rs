//! Where virtual machines are kept: one directory per VM, named by its ID, holding `vm.toml`,
//! its disk images, UEFI variables and TPM state.

use crate::{Error, VmConfig};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const CONFIG_FILE: &str = "vm.toml";

pub struct Store {
    root: PathBuf,
}

/// A VM in the store.
#[derive(Clone, Debug)]
pub struct Entry {
    pub dir: PathBuf,
    pub config: VmConfig,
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
    /// skipped, so one broken VM does not hide the others.
    pub fn list(&self) -> Vec<Entry> {
        let Ok(entries) = std::fs::read_dir(&self.root) else { return Vec::new() };
        let mut out: Vec<Entry> = entries
            .flatten()
            .filter(|e| e.path().join(CONFIG_FILE).is_file())
            .filter_map(|e| match self.load_dir(&e.path()) {
                Ok(entry) => Some(entry),
                Err(err) => {
                    log::warn!("skipping {}: {err}", e.path().display());
                    None
                }
            })
            .collect();
        out.sort_by_key(|e| e.config.name.to_lowercase());
        out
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
    /// beside and renamed over the old one, so a crash leaves one or the other.
    pub fn save(&self, config: &VmConfig) -> Result<PathBuf, Error> {
        config.validate()?;
        let dir = self.dir_of(config.id);
        std::fs::create_dir_all(&dir).map_err(Error::io(&dir))?;
        let path = dir.join(CONFIG_FILE);
        let tmp = dir.join(format!(".{CONFIG_FILE}.tmp"));
        std::fs::write(&tmp, config.to_toml()).map_err(Error::io(&tmp))?;
        std::fs::rename(&tmp, &path).map_err(Error::io(&path))?;
        Ok(dir)
    }

    /// Removes a VM and everything in its directory.
    pub fn delete(&self, id: Uuid) -> Result<(), Error> {
        let dir = self.dir_of(id);
        std::fs::remove_dir_all(&dir).map_err(Error::io(&dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GuestOs;

    #[test]
    fn save_list_load_delete() {
        let root = std::env::temp_dir().join(format!("vcube-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Store::at(&root);
        assert!(store.list().is_empty());
        let b = VmConfig::new("b", GuestOs::Linux);
        let a = VmConfig::new("A", GuestOs::Windows);
        store.save(&b).unwrap();
        store.save(&a).unwrap();
        std::fs::create_dir_all(root.join("broken")).unwrap();
        std::fs::write(root.join("broken").join(CONFIG_FILE), "nonsense").unwrap();
        let names: Vec<String> = store.list().into_iter().map(|e| e.config.name).collect();
        assert_eq!(names, ["A", "b"]);
        assert_eq!(store.load(a.id).unwrap().config, a);
        store.delete(a.id).unwrap();
        assert_eq!(store.list().len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
