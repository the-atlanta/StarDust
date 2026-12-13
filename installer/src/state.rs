//! Состояние установки: установленные версии компонентов и откат.

use std::path::{Path, PathBuf};

use crate::install::is_safe_version;
use crate::{InstallError, Result};

/// Каталог компонента: `components/<comp>-<version>`.
pub fn component_dir(root: &Path, component: &str, version: &str) -> Result<PathBuf> {
    if !matches!(component, "core" | "winui" | "gpui") || !is_safe_version(version) {
        return Err(InstallError::new(
            "installer.bad_component",
            "недопустимый компонент или версия",
        ));
    }
    Ok(root
        .join("components")
        .join(format!("{component}-{version}")))
}

/// Установленные версии компонентов и предыдущие (для отката).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InstallState {
    #[serde(default)]
    pub core: Option<String>,
    #[serde(default)]
    pub winui: Option<String>,
    #[serde(default)]
    pub gpui: Option<String>,
    #[serde(default)]
    pub prev_core: Option<String>,
    #[serde(default)]
    pub prev_winui: Option<String>,
    #[serde(default)]
    pub prev_gpui: Option<String>,
}

impl InstallState {
    pub fn get(&self, component: &str) -> Option<&str> {
        match component {
            "core" => self.core.as_deref(),
            "winui" => self.winui.as_deref(),
            "gpui" => self.gpui.as_deref(),
            _ => None,
        }
    }

    fn slot_mut(&mut self, component: &str) -> Option<(&mut Option<String>, &mut Option<String>)> {
        match component {
            "core" => Some((&mut self.core, &mut self.prev_core)),
            "winui" => Some((&mut self.winui, &mut self.prev_winui)),
            "gpui" => Some((&mut self.gpui, &mut self.prev_gpui)),
            _ => None,
        }
    }
}

pub fn state_path(root: &Path) -> PathBuf {
    root.join("state").join("versions.json")
}

/// Состояние установки. Нет файла — пустое состояние; битый — честная ошибка
/// (апдейтер не должен молча сбрасывать установленное в никуда).
pub fn load_state(root: &Path) -> Result<InstallState> {
    match std::fs::read(state_path(root)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
            InstallError::new("installer.bad_state", "файл версий повреждён")
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(InstallState::default()),
        Err(e) => Err(InstallError::new("installer.fs", format!("состояние: {e}"))),
    }
}

pub fn save_state(root: &Path, state: &InstallState) -> Result<()> {
    let dir = root.join("state");
    std::fs::create_dir_all(&dir)
        .map_err(|e| InstallError::new("installer.fs", format!("каталог состояния: {e}")))?;
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|e| InstallError::new("installer.fs", format!("состояние: {e}")))?;
    let tmp = dir.join(format!("versions.json.tmp-{}", std::process::id()));
    std::fs::write(&tmp, &bytes)
        .map_err(|e| InstallError::new("installer.fs", format!("состояние: {e}")))?;
    std::fs::rename(&tmp, state_path(root))
        .map_err(|e| InstallError::new("installer.fs", format!("состояние: {e}")))?;
    Ok(())
}

/// Зафиксировать новую версию компонента, прошлую — в откат.
pub fn record_component(root: &Path, component: &str, version: &str) -> Result<InstallState> {
    if !is_safe_version(version) {
        return Err(InstallError::new("installer.bad_version", "недопустимая версия"));
    }
    let mut state = load_state(root)?;
    let Some((current, prev)) = state.slot_mut(component) else {
        return Err(InstallError::new(
            "installer.bad_component",
            "недопустимый компонент",
        ));
    };
    if current.as_deref() != Some(version) {
        *prev = current.take();
        *current = Some(version.to_string());
    }
    save_state(root, &state)?;
    Ok(state)
}

/// Откатить все компоненты с записанной предыдущей версией.
pub fn rollback_components(root: &Path) -> Result<bool> {
    let mut state = load_state(root)?;
    let swapped = [
        (&mut state.core, &mut state.prev_core),
        (&mut state.winui, &mut state.prev_winui),
        (&mut state.gpui, &mut state.prev_gpui),
    ];
    let mut any = false;
    for (current, prev) in swapped {
        if prev.is_some() {
            std::mem::swap(current, prev);
            any = true;
        }
    }
    if any {
        save_state(root, &state)?;
    }
    Ok(any)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let path = std::env::temp_dir()
            .join(format!("stardust-installer-state-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn state_roundtrip_and_rollback() {
        let root = temp_root("state");
        assert_eq!(load_state(&root).unwrap(), InstallState::default());
        record_component(&root, "core", "0.1.0").unwrap();
        record_component(&root, "core", "0.2.0").unwrap();
        record_component(&root, "winui", "0.2.0").unwrap();
        let state = load_state(&root).unwrap();
        assert_eq!(state.get("core"), Some("0.2.0"));
        assert_eq!(state.prev_core.as_deref(), Some("0.1.0"));
        assert_eq!(state.get("winui"), Some("0.2.0"));
        assert!(rollback_components(&root).unwrap());
        let state = load_state(&root).unwrap();
        assert_eq!(state.get("core"), Some("0.1.0"));
        assert_eq!(state.get("winui"), Some("0.2.0"), "без prev не трогаем");
        assert!(record_component(&root, "bogus", "1.0.0").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

}
