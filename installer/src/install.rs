//! Безопасная распаковка клиента и атомарная смена версии с откатом.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{InstallError, Result};

/// Максимальный размер одного файла пакета: клиент — это exe, dll и ресурсы,
/// гигабайтные файлы в нём не нужны.
const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Сверка хэша без регистрозависимости: хэши в манифесте бывают в верхнем
/// регистре.
pub fn sha256_matches(bytes: &[u8], expected_hex: &str) -> bool {
    sha256_hex(bytes).eq_ignore_ascii_case(expected_hex.trim())
}

/// Имена записей zip не должны выходить за каталог установки.
pub fn validate_entry(name: &str) -> Result<()> {
    let bad = name.is_empty()
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\0')
        || name.split(['/', '\\']).any(|part| part == "..")
        || (name.len() > 1 && name.as_bytes()[1] == b':');
    if bad {
        return Err(InstallError::new(
            "installer.zip_traversal",
            format!("опасный путь в пакете: {name}"),
        ));
    }
    Ok(())
}

/// Распаковать пакет в `dest`: сначала проверяются ВСЕ имена, потом пишем.
pub fn extract_zip(bytes: &[u8], dest: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| InstallError::new("installer.bad_zip", "пакет клиента повреждён"))?;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|_| InstallError::new("installer.bad_zip", "пакет клиента повреждён"))?;
        validate_entry(entry.name())?;
    }
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|_| InstallError::new("installer.bad_zip", "пакет клиента повреждён"))?;
        if entry.is_dir() {
            continue;
        }
        if entry.size() > MAX_ENTRY_BYTES {
            return Err(InstallError::new(
                "installer.entry_too_large",
                format!("слишком большой файл в пакете: {}", entry.name()),
            ));
        }
        let out = dest.join(entry.name());
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| InstallError::new("installer.fs", format!("каталог: {e}")))?;
        }
        let mut buf = Vec::with_capacity(entry.size() as usize);
        std::io::Read::read_to_end(&mut entry, &mut buf)
            .map_err(|_| InstallError::new("installer.bad_zip", "пакет клиента повреждён"))?;
        std::fs::write(&out, &buf)
            .map_err(|e| InstallError::new("installer.fs", format!("файл: {e}")))?;
    }
    Ok(())
}

pub use crate::state::{
    component_dir, load_state, record_component, rollback_components, save_state,
    InstallState,
};

/// Имя каталога версии: только безопасные символы.
pub fn is_safe_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 32
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

pub fn version_dir(root: &Path, version: &str) -> Result<PathBuf> {
    if !is_safe_version(version) {
        return Err(InstallError::new("installer.bad_version", "недопустимая версия"));
    }
    Ok(root.join(format!("app-{version}")))
}

/// В распакованном компоненте должен быть его главный exe.
pub fn ensure_component_download_marker(dir: &Path, component: &str) -> Result<()> {
    let exe = match component {
        "core" => "stardust-core.exe",
        "winui" => "StardustApp.exe",
        "gpui" => "stardust-gpui.exe",
        _ => {
            return Err(InstallError::new(
                "installer.bad_component",
                "недопустимый компонент",
            ))
        }
    };
    if !dir.join(exe).exists() {
        return Err(InstallError::new(
            "installer.bad_package",
            format!("в пакете {component} нет {exe}"),
        ));
    }
    Ok(())
}

/// Переключить текущую версию: `prev.txt` хранит прошлую для отката.
pub fn switch_current(root: &Path, version: &str) -> Result<()> {
    let dir = version_dir(root, version)?;
    if !dir.is_dir() {
        return Err(InstallError::new(
            "installer.missing_version",
            "каталог новой версии не найден",
        ));
    }
    let current = root.join("current.txt");
    if let Ok(previous) = std::fs::read_to_string(&current) {
        let previous = previous.trim();
        if !previous.is_empty() && previous != version {
            std::fs::write(root.join("prev.txt"), previous)
                .map_err(|e| InstallError::new("installer.fs", format!("prev: {e}")))?;
        }
    }
    std::fs::write(&current, version)
        .map_err(|e| InstallError::new("installer.fs", format!("current: {e}")))?;
    Ok(())
}

pub fn current_version(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("current.txt")).ok()?;
    let version = text.trim().to_string();
    (!version.is_empty()).then_some(version)
}

/// Откат на прошлую версию. `false` — откатываться некуда.
pub fn rollback(root: &Path) -> Result<bool> {
    let previous = match std::fs::read_to_string(root.join("prev.txt")) {
        Ok(text) if !text.trim().is_empty() => text.trim().to_string(),
        _ => return Ok(false),
    };
    if !version_dir(root, &previous)?.is_dir() {
        return Ok(false);
    }
    std::fs::write(root.join("current.txt"), &previous)
        .map_err(|e| InstallError::new("installer.fs", format!("rollback: {e}")))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "stardust-installer-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn sha256_and_hex_compare_case_insensitive() {
        let hex = sha256_hex(b"hello");
        assert!(sha256_matches(b"hello", &hex));
        assert!(sha256_matches(b"hello", &hex.to_uppercase()));
        assert!(!sha256_matches(b"other", &hex));
    }

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        for bad in ["../evil.exe", "a/../../b", "/etc/passwd", "C:/windows/x", "a\0b"] {
            assert!(validate_entry(bad).is_err(), "{bad} должен быть отклонён");
        }
        assert!(validate_entry("StardustApp.exe").is_ok());
        assert!(validate_entry("Assets/logo.png").is_ok());
    }

    #[test]
    fn rejects_bad_zip_bytes() {
        let root = temp_root("badzip");
        let err = extract_zip(b"not a zip", &root).unwrap_err();
        assert_eq!(err.code, "installer.bad_zip");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn switch_and_rollback_swap_current_version() {
        let root = temp_root("switch");
        for version in ["0.1.0", "0.2.0"] {
            std::fs::create_dir_all(version_dir(&root, version).unwrap()).unwrap();
        }
        switch_current(&root, "0.1.0").unwrap();
        assert_eq!(current_version(&root).as_deref(), Some("0.1.0"));
        switch_current(&root, "0.2.0").unwrap();
        assert_eq!(current_version(&root).as_deref(), Some("0.2.0"));
        assert!(rollback(&root).unwrap());
        assert_eq!(current_version(&root).as_deref(), Some("0.1.0"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_unsafe_version_names() {
        let root = temp_root("versions");
        for bad in ["", "../x", "a/b", "a\\b"] {
            assert!(version_dir(&root, bad).is_err(), "{bad} должен быть отклонён");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
