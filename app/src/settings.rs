//! User settings, stored as TOML in `~/Library/Application Support/subtrans/settings.toml`.

use crate::models::ModelChoice;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// Hide the subtitle bar while an app other than Chrome is active.
    pub only_over_chrome: bool,
    pub target_lang: String,
    pub model: ModelChoice,
    pub show_original: bool,
    /// Sound descriptions and speaker labels in `[…]` (SDH subtitles).
    pub show_brackets: bool,
    pub font_size: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { enabled: true, only_over_chrome: true, target_lang: "bg".into(), model: ModelChoice::Gemma4B, show_original: false, show_brackets: true, font_size: 28.0 }
    }
}

pub fn settings_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("subtrans").join("settings.toml")
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(&settings_path())
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&settings_path())
    }

    /// Defaults when missing; a corrupt file is kept as `<name>.bak` and defaults are used.
    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        match toml::from_str(&text) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("settings unreadable ({e}); using defaults");
                let mut bak = path.as_os_str().to_owned();
                bak.push(".bak");
                let _ = std::fs::rename(path, PathBuf::from(bak));
                Self::default()
            }
        }
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, toml::to_string(self).map_err(io::Error::other)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModelChoice;

    #[test]
    fn settings_defaults_and_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let d = Settings::load_from(&path);
        assert_eq!(d, Settings::default());
        assert!(d.enabled && !d.show_original);
        assert!(d.only_over_chrome);
        assert_eq!((d.target_lang.as_str(), d.model, d.font_size), ("bg", ModelChoice::Gemma4B, 28.0));
        let changed = Settings { only_over_chrome: false, target_lang: "de".into(), model: ModelChoice::Gemma12B, font_size: 34.0, ..d };
        changed.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), changed);
    }

    #[test]
    fn old_file_without_only_over_chrome_gets_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "enabled = false\n").unwrap();
        let s = Settings::load_from(&path);
        assert!(!s.enabled && s.only_over_chrome);
    }

    #[test]
    fn corrupt_settings_fall_back_to_defaults_and_keep_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "this is = = not toml").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        assert_eq!(std::fs::read_to_string(dir.path().join("settings.toml.bak")).unwrap(), "this is = = not toml");
    }
}
