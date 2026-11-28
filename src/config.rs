use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Persisted application preferences and workspace state.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct AppConfig {
    pub last_opened_folder: Option<PathBuf>,
    #[serde(default)]
    pub theme_mode: Option<String>,
    #[serde(default)]
    pub sidebar_visible: Option<bool>,
    #[serde(default)]
    pub split_layout: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub follow_redirects: Option<bool>,
    #[serde(default)]
    pub allow_insecure_tls: Option<bool>,
}

impl AppConfig {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("api-client")
            .join("config.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        if let Ok(content) = std::fs::read_to_string(path) {
            serde_json::from_str(&content).unwrap_or_default()
        } else {
            Self::default()
        }
    }

    pub fn save(&self) {
        self.save_to(&Self::path());
    }

    pub fn save_to(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(content) = serde_json::to_string_pretty(self) {
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.json");
            let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
            if std::fs::write(&tmp_path, content).is_ok() {
                if std::fs::rename(&tmp_path, path).is_err() {
                    let _ = std::fs::remove_file(&tmp_path);
                }
            } else {
                let _ = std::fs::remove_file(&tmp_path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_config() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("nested").join("config.json");
        let cfg = AppConfig {
            last_opened_folder: Some(PathBuf::from("/tmp/example")),
            theme_mode: Some("dark".to_string()),
            sidebar_visible: Some(false),
            split_layout: Some("horizontal".to_string()),
            timeout_secs: Some(45),
            follow_redirects: Some(false),
            allow_insecure_tls: Some(true),
        };
        cfg.save_to(&path);
        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded, cfg);
    }

    #[test]
    fn load_missing_returns_default() {
        let dir = tempfile::tempdir().expect("temp dir");
        let loaded = AppConfig::load_from(&dir.path().join("missing.json"));
        assert_eq!(loaded, AppConfig::default());
    }
}
