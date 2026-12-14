//! Раскладка данных ядра (design §7.2): всё внутри одного data dir,
//! переопределение — `STARDUST_DATA_DIR` (см. `config.rs`).

use std::fmt;
use std::path::PathBuf;

use crate::error::{DomainError, ErrorKind, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceKey {
    pub server_id: String,
    pub build_key: String,
    pub loader: String,
}

impl InstanceKey {
    /// Сегмент пути из недоверенных данных манифеста: непустой, без
    /// `/`, `\`, `..`, NUL (hostile-path граница, design §9.2).
    pub fn validate_segment(s: &str) -> Result<()> {
        let invalid = s.is_empty()
            || s.contains('/')
            || s.contains('\\')
            || s.contains("..")
            || s.contains('\0');
        if invalid {
            return Err(DomainError::new(
                ErrorKind::InvalidInput,
                "paths.invalid_segment",
                false,
            ));
        }
        Ok(())
    }
}

impl fmt::Display for InstanceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}/{}", self.server_id, self.build_key, self.loader)
    }
}

#[derive(Debug, Clone)]
pub struct DataPaths {
    pub root: PathBuf,
}

impl DataPaths {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn settings_bak(&self) -> PathBuf {
        self.root.join("settings.json.bak")
    }

    pub fn session_dir(&self) -> PathBuf {
        self.root.join("session")
    }

    pub fn profile_cache(&self) -> PathBuf {
        self.root.join("profile-cache.json")
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.root.join("instances")
    }

    pub fn skins_cache_dir(&self) -> PathBuf {
        self.root.join("cache").join("skins")
    }

    pub fn instance_dir(&self, key: &InstanceKey) -> PathBuf {
        self.instances_dir()
            .join(&key.server_id)
            .join(&key.build_key)
            .join(&key.loader)
    }

    pub fn manifest_cache(&self, key: &InstanceKey) -> PathBuf {
        self.instance_dir(key).join("manifest-cache.json")
    }

    pub fn mod_choices(&self, key: &InstanceKey) -> PathBuf {
        self.instance_dir(key).join("mod-choices.json")
    }

    pub fn selected_profile(&self, key: &InstanceKey) -> PathBuf {
        self.instance_dir(key).join("selected-profile.json")
    }

    pub fn managed_files(&self, key: &InstanceKey) -> PathBuf {
        self.instance_dir(key).join("managed-files.json")
    }

    pub fn java_runtime_dir(&self, vendor: &str, major: u32) -> PathBuf {
        self.root
            .join("java")
            .join(vendor)
            .join(major.to_string())
    }

    /// Pre-core layout used by the legacy launcher installs:
    /// `<root>/runtime/<vendor>/java-<major>`. Probed as a fallback so
    /// an existing managed runtime is reused instead of re-downloaded.
    pub fn legacy_java_runtime_dir(&self, vendor: &str, major: u32) -> PathBuf {
        self.root
            .join("runtime")
            .join(vendor)
            .join(format!("java-{major}"))
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn core_log(&self) -> PathBuf {
        self.logs_dir().join("core.log")
    }

    pub fn updates_dir(&self) -> PathBuf {
        self.root.join("updates")
    }

    pub fn diagnostics_dir(&self) -> PathBuf {
        self.root.join("diagnostics")
    }

    pub fn queue_store(&self) -> PathBuf {
        self.root.join("queues.redb")
    }

    /// Папка данных старого лаунчера — источник автопереноса входа.
    /// Windows/`%APPDATA%\com.stardust.launcher`, macOS
    /// `~/Library/Application Support/com.stardust.launcher`.
    ///
    /// ProjectDirs на Windows строит config_dir как
    /// `%APPDATA%\stardust\launcher` (вложенно, без qualifier), а старый
    /// Tauri-лаунчер лежал одним сегментом `com.stardust.launcher` —
    /// поэтому проверяем оба кандидата и берём первый с `session.json`.
    pub fn legacy_launcher_dir() -> Option<PathBuf> {
        let mut candidates = legacy_candidates(directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()));
        if let Some(dirs) = directories::ProjectDirs::from("com", "stardust", "launcher") {
            let config = dirs.config_dir().to_path_buf();
            if !candidates.contains(&config) {
                candidates.push(config);
            }
        }
        candidates
            .iter()
            .find(|dir| dir.join("session.json").exists())
            .cloned()
            .or_else(|| candidates.into_iter().next())
    }

    /// Файл-указатель на выбранный пользователем data dir (за пределами
    /// data dir не живёт — потому отдельный от `settings`).
    pub fn data_location_file() -> PathBuf {
        directories::ProjectDirs::from("com", "stardust", "launcher")
            .map(|dirs| dirs.data_dir().join("data-location.json"))
            .unwrap_or_else(|| PathBuf::from("./stardust-data/data-location.json"))
    }
}

/// Ручные кандидаты папки старого Tauri-лаунчера (один сегмент
/// `com.stardust.launcher` под базой конфига), в порядке приоритета.
fn legacy_candidates(home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(PathBuf::from(appdata).join("com.stardust.launcher"));
    }
    if let Some(home) = home {
        #[cfg(target_os = "macos")]
        out.push(
            home.join("Library")
                .join("Application Support")
                .join("com.stardust.launcher"),
        );
        #[cfg(target_os = "linux")]
        out.push(home.join(".config").join("com.stardust.launcher"));
        #[cfg(windows)]
        out.push(
            home.join("AppData")
                .join("Roaming")
                .join("com.stardust.launcher"),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_key_segments_are_validated() {
        assert!(InstanceKey::validate_segment("fabric").is_ok());
        for bad in ["", "a/b", "a\\b", "..", "../x", "a\0b"] {
            let err = InstanceKey::validate_segment(bad).unwrap_err();
            assert_eq!(err.kind, ErrorKind::InvalidInput);
            assert_eq!(err.code, "paths.invalid_segment");
        }
    }

    #[test]
    fn legacy_candidates_are_single_segment() {
        for dir in legacy_candidates(Some(PathBuf::from("/home/test"))) {
            assert_eq!(
                dir.file_name().and_then(|s| s.to_str()),
                Some("com.stardust.launcher"),
                "{dir:?}"
            );
        }
    }

    #[test]
    fn settings_and_bak_paths_match() {
        let paths = DataPaths::new(PathBuf::from("/tmp/stardust"));
        assert_eq!(paths.settings_bak(), paths.settings().with_extension("json.bak").parent().unwrap().join("settings.json.bak"));
        assert!(paths.settings().ends_with("settings.json"));
    }
}
