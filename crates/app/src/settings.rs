//! Persisted user settings (`$HOME/.config/cad-rs/settings.json`).
//! Defaults-on; a missing or malformed file never blocks startup.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_true")]
    pub show_points: bool,
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self { show_points: true }
    }
}

impl Settings {
    /// Missing or malformed file → defaults (a bad settings file must
    /// never block startup); the reason goes to stderr.
    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
        {
            Some(s) => s,
            None => {
                eprintln!("settings: using defaults (unreadable or missing {path:?})");
                Self::default()
            }
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }

    /// `$HOME/.config/cad-rs/settings.json`; None when HOME is unset
    /// (the caller falls back to defaults).
    pub fn default_path() -> Option<PathBuf> {
        Self::default_path_from(std::env::var("HOME").ok())
    }

    /// The pure core of `default_path` — env-free for tests.
    fn default_path_from(home: Option<String>) -> Option<PathBuf> {
        Some(PathBuf::from(home?).join(".config/cad-rs/settings.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_save_load() {
        let path = std::env::temp_dir().join(format!("cadrs-set-{}.json", std::process::id()));
        let s = Settings { show_points: false };
        s.save_to(&path).unwrap();
        assert!(!Settings::load_from(&path).show_points);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn missing_file_yields_defaults() {
        let path = std::env::temp_dir().join("cadrs-set-nonexistent.json");
        let _ = std::fs::remove_file(&path);
        assert!(Settings::load_from(&path).show_points);
    }

    #[test]
    fn malformed_file_yields_defaults() {
        let path = std::env::temp_dir().join(format!("cadrs-set-bad-{}.json", std::process::id()));
        std::fs::write(&path, "not json at all").unwrap();
        assert!(Settings::load_from(&path).show_points);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn future_file_with_missing_keys_loads() {
        let path = std::env::temp_dir().join(format!("cadrs-set-fut-{}.json", std::process::id()));
        std::fs::write(&path, "{}").unwrap();
        assert!(Settings::load_from(&path).show_points);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn default_path_without_home_is_none() {
        // Pure variant: no process-env mutation (tests run in parallel).
        assert!(Settings::default_path_from(None).is_none());
    }

    #[test]
    fn default_path_uses_config_dir() {
        let p = Settings::default_path_from(Some("/home/tester".into())).unwrap();
        assert!(p.ends_with(".config/cad-rs/settings.json"), "got {p:?}");
    }
}
