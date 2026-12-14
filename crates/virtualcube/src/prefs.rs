//! The application's own preferences, kept in `$XDG_CONFIG_HOME/virtualcube/settings.toml`.
//! Machines' settings are in their own `vm.toml`; these are about the window.

use crate::i18n::LangChoice;
use crate::ui::theme::ThemeChoice;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How a guest's screen is fitted into the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scaling {
    /// As large as fits, keeping its shape.
    #[default]
    Fit,
    /// One guest pixel per screen pixel (when it fits), for sharp text.
    Native,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeChoice,
    pub language: LangChoice,
    pub scaling: Scaling,
    /// Share the clipboard with guests (with the guest agent).
    pub clipboard: bool,
    /// Live previews of running machines in the library.
    pub previews: bool,
    /// Seconds to wait for guests to shut down when quitting, before turning them off.
    pub shutdown_timeout: u32,
    pub sidebar: bool,
    /// The host keyboard's layout, to find the physical keys the guest gets.
    pub keyboard_layout: crate::input::HostLayout,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            language: LangChoice::System,
            scaling: Scaling::Fit,
            clipboard: true,
            previews: true,
            shutdown_timeout: 60,
            sidebar: true,
            keyboard_layout: crate::input::HostLayout::Auto,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("virtualcube/settings.toml"))
}

impl Prefs {
    /// The saved preferences; the defaults when there are none or they cannot be read (an
    /// unknown key from a newer version is ignored, not an error).
    pub fn load() -> Self {
        let Some(path) = path() else { return Self::default() };
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                log::warn!("{}: {e}; using the defaults", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Saves, through a temporary file, so a crash leaves the old file or the new one.
    pub fn save(&self) {
        let Some(path) = path() else { return };
        let result = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(path.parent().expect("has a parent"))?;
            let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
            std::fs::write(&tmp, toml::to_string_pretty(self).map_err(std::io::Error::other)?)?;
            std::fs::rename(&tmp, &path)
        })();
        if let Err(e) = result {
            log::warn!("cannot save {}: {e}", path.display());
        }
    }

    pub fn shutdown_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.shutdown_timeout.clamp(5, 600) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_unknown_keys() {
        let p = Prefs { theme: ThemeChoice::Light, language: LangChoice::Japanese, ..Prefs::default() };
        let text = toml::to_string_pretty(&p).unwrap();
        assert_eq!(toml::from_str::<Prefs>(&text).unwrap(), p);
        let newer: Prefs = toml::from_str("theme = \"dark\"\nsomething-new = 1\n").unwrap();
        assert_eq!(newer.theme, ThemeChoice::Dark);
        assert!(newer.clipboard);
    }
}
