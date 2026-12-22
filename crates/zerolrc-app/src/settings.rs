//! Persistent user settings.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use zerolrc_core::normalize;

/// Persistent user settings, stored as TOML in the user config directory
/// (`%APPDATA%\zerolrc\settings.toml` on Windows).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folder scanned for lyrics files.
    pub lyrics_dir: Option<PathBuf>,
    /// GSMTC app id (e.g. `AIMP.exe`) to follow when several sessions play.
    pub preferred_app: Option<String>,
    /// Per-song offset in ms, keyed by [`Settings::offset_key`].
    pub offsets_ms: BTreeMap<String, i64>,
    /// Lyrics file chosen by the user for songs with several matches.
    pub chosen_files: BTreeMap<String, PathBuf>,
}

impl Settings {
    /// Loads the settings file, falling back to defaults when it is missing
    /// or invalid.
    pub fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        toml::from_str(&text).unwrap_or_default()
    }

    /// Saves the settings file, creating its directory if needed.
    pub fn save(&self) -> io::Result<()> {
        let Some(path) = settings_path() else {
            return Err(io::Error::other("no config directory available"));
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        fs::write(path, text)
    }

    /// Key used to persist the offset of a song.
    pub fn offset_key(artist: &str, title: &str) -> String {
        format!("{} - {}", normalize(artist), normalize(title))
    }
}

/// Location of the settings file.
pub fn settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("zerolrc").join("settings.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_key_is_normalized() {
        assert_eq!(
            Settings::offset_key("AC/DC", "Highway to Hell"),
            Settings::offset_key("AC_DC", "HIGHWAY TO HELL")
        );
        assert_eq!(
            Settings::offset_key("Bogotá", "Canción"),
            "bogota - cancion"
        );
    }

    #[test]
    fn toml_roundtrip() {
        let mut settings = Settings {
            lyrics_dir: Some(PathBuf::from(r"C:\Lyrics")),
            preferred_app: Some("AIMP.exe".to_owned()),
            ..Settings::default()
        };
        settings
            .offsets_ms
            .insert("linkin park - burn it down".to_owned(), 300);
        settings.chosen_files.insert(
            "ac dc - are you ready".to_owned(),
            PathBuf::from(r"C:\Lyrics\AC_DC - ARE YOU READY.lrc"),
        );

        let text = toml::to_string_pretty(&settings).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back, settings);
    }

    #[test]
    fn invalid_toml_falls_back_to_defaults() {
        let text = "not [ valid toml";
        let settings: Settings = toml::from_str(text).unwrap_or_default();
        assert_eq!(settings, Settings::default());
    }
}
