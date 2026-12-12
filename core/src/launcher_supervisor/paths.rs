//! Варианты лаунчера и пути их бинарей.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::switch;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LauncherVariantKind {
    Macos,
    Gpui,
    Winui,
}

impl LauncherVariantKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            LauncherVariantKind::Macos => "macos",
            LauncherVariantKind::Gpui => "gpui",
            LauncherVariantKind::Winui => "winui",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LauncherPaths {
    pub macos: PathBuf,
    pub gpui: PathBuf,
    pub winui: PathBuf,
}

/// Бинарь, лежащий рядом с ядром (комплект Windows), иначе поиск по PATH.
fn beside_core(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&file)))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| switch::resolve_on_path(&file))
}

fn configured(key: &str, default: impl FnOnce() -> PathBuf) -> PathBuf {
    std::env::var_os(key).map(PathBuf::from).unwrap_or_else(default)
}

impl LauncherPaths {
    /// Пути бинарей из env конфига ядра (явный env — единственный
    /// канал конфигурации; лаунчер ядро не конфигурирует).
    pub fn from_env() -> Self {
        Self {
            macos: configured("STARDUST_LAUNCHER_PATH_MACOS", || {
                PathBuf::from("/Applications/Stardust.app/Contents/MacOS/Stardust")
            }),
            gpui: configured("STARDUST_LAUNCHER_PATH_GPUI", || beside_core("stardust-gpui")),
            winui: configured("STARDUST_LAUNCHER_PATH_WINUI", || beside_core("StardustApp")),
        }
    }

    pub fn for_variant(&self, variant: LauncherVariantKind) -> &Path {
        match variant {
            LauncherVariantKind::Macos => &self.macos,
            LauncherVariantKind::Gpui => &self.gpui,
            LauncherVariantKind::Winui => &self.winui,
        }
    }
}
