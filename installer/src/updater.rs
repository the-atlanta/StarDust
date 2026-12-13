//! Апдейтер компонентов: манифесты канала, скачивание в staging,
//! проверка подписи/хэша, переключение версии. Сеть или битый манифест
//! при живом установленном компоненте — не блокер запуска.

use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use stardust_update_sign::{compare_versions, UpdateManifestDto};

use crate::install::{
    component_dir, ensure_component_download_marker, record_component, sha256_matches,
};
use crate::manifest::parse_and_verify;
use crate::{InstallError, Result};

pub const COMPONENTS: [&str; 3] = ["core", "winui", "gpui"];

/// Нужна ли эта версия вместо установленной.
pub fn needs_update(installed: Option<&str>, dto: &UpdateManifestDto) -> bool {
    match installed {
        None => true,
        Some(current) => compare_versions(&dto.version, current) == std::cmp::Ordering::Greater,
    }
}

pub fn manifest_url(base: &str, component: &str) -> String {
    format!("{}/{}.json", base.trim_end_matches('/'), component)
}

pub(crate) fn http_get(url: &str, timeout_secs: u64) -> Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .build();
    let response = agent
        .get(url)
        .call()
        .map_err(|e| InstallError::new("installer.network", format!("сеть: {e}")))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut response.into_reader(), &mut bytes)
        .map_err(|e| InstallError::new("installer.network", format!("чтение: {e}")))?;
    Ok(bytes)
}

/// Скачать и проверить манифест компонента. `None` — сеть недоступна
/// (мягкий отказ: вызывающий решает, блокер это или нет).
pub fn fetch_manifest(base: &str, component: &str) -> Result<Option<UpdateManifestDto>> {
    match http_get(&manifest_url(base, component), 10) {
        Ok(bytes) => Ok(Some(parse_and_verify(&bytes)?)),
        Err(err) if err.code == "installer.network" => {
            eprintln!("{component}: канал недоступен ({err}) — пропускаем");
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

/// Обеспечить компонент актуальной версией. Возвращает установленную версию
/// после вызова (`Some`), если есть что запускать; `None` только когда
/// компонента нет и скачать не удалось (тогда вызывающий решает, ошибка это).
#[allow(clippy::too_many_arguments)]
pub fn ensure_component(
    root: &Path,
    base: &str,
    component: &str,
    installed: Option<&str>,
    manifest_override: Option<&str>,
) -> Result<Option<String>> {
    let dto = match manifest_override {
        Some(url) => {
            let bytes = http_get(url, 10)?;
            Some(parse_and_verify(&bytes)?)
        }
        None => fetch_manifest(base, component)?,
    };
    let Some(dto) = dto else {
        return Ok(installed.map(str::to_string));
    };
    if !needs_update(installed, &dto) {
        println!("{component}: уже актуальная версия {}", dto.version);
        return Ok(Some(dto.version));
    }
    match download_and_install(root, component, &dto) {
        Ok(()) => Ok(Some(dto.version)),
        Err(err) => {
            if installed.is_some() {
                eprintln!("{component}: обновление не удалось ({err}) — остаёмся на установленной версии");
                Ok(installed.map(str::to_string))
            } else {
                Err(err)
            }
        }
    }
}

fn download_and_install(root: &Path, component: &str, dto: &UpdateManifestDto) -> Result<()> {
    println!("{component}: скачиваем версию {}…", dto.version);
    let package = http_get(&dto.url, 120)?;
    if !sha256_matches(&package, &dto.sha256) {
        return Err(InstallError::new(
            "installer.bad_hash",
            format!("{component}: хэш пакета не совпал с манифестом"),
        ));
    }
    let target = component_dir(root, component, &dto.version)?;
    let staging = root
        .join("staging")
        .join(format!("{component}-{}", dto.version));
    let _ = std::fs::remove_dir_all(&staging);
    crate::install::extract_zip(&package, &staging)?;
    ensure_component_download_marker(&staging, component)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| InstallError::new("installer.fs", format!("каталог: {e}")))?;
    }
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&staging, &target)
        .map_err(|e| InstallError::new("installer.fs", format!("фиксация версии: {e}")))?;
    record_component(root, component, &dto.version)?;
    println!("{component}: установлена версия {}", dto.version);
    Ok(())
}

/// Подложить актуальное ядро рядом с WinUI (она ищет exe рядом с собой).
pub fn ensure_core_by_winui(root: &Path, state: &crate::install::InstallState) -> Result<()> {
    let (Some(core_v), Some(winui_v)) = (state.get("core"), state.get("winui")) else {
        return Err(InstallError::new(
            "installer.missing_component",
            "ядро или WinUI не установлены",
        ));
    };
    let src = component_dir(root, "core", core_v)?.join("stardust-core.exe");
    if !src.exists() {
        return Err(InstallError::new(
            "installer.missing_core",
            "stardust-core.exe не найден в установленном ядре",
        ));
    }
    let dst = component_dir(root, "winui", winui_v)?.join("stardust-core.exe");
    let same = std::fs::metadata(&dst).map(|m| m.len()).ok()
        == std::fs::metadata(&src).map(|m| m.len()).ok();
    if !same {
        std::fs::copy(&src, &dst)
            .map_err(|e| InstallError::new("installer.fs", format!("ядро рядом с WinUI: {e}")))?;
    }
    Ok(())
}

/// Поднять ядро для GPUI, если никто не слушает стандартный порт.
pub fn start_core(root: &Path, state: &crate::install::InstallState) -> Result<()> {
    if core_listening() {
        return Ok(());
    }
    let Some(core_v) = state.get("core") else {
        return Err(InstallError::new(
            "installer.missing_component",
            "ядро не установлено",
        ));
    };
    let exe = component_dir(root, "core", core_v)?.join("stardust-core.exe");
    if !exe.exists() {
        return Err(InstallError::new(
            "installer.missing_core",
            "stardust-core.exe не найден",
        ));
    }
    std::process::Command::new(&exe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| InstallError::new("installer.core_start", format!("ядро: {e}")))?;
    for _ in 0..30 {
        if core_listening() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(InstallError::new(
        "installer.core_start_failed",
        "ядро не поднялось за 15 секунд",
    ))
}

/// Слушает ли ядро на стандартном порту.
pub fn core_listening() -> bool {
    TcpStream::connect_timeout(
        &"127.0.0.1:47627".parse().expect("статичный адрес"),
        Duration::from_millis(300),
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dto(version: &str) -> UpdateManifestDto {
        UpdateManifestDto {
            version: version.to_string(),
            channel: "stable".to_string(),
            url: "https://star.mitsuki.cc/x.zip".to_string(),
            sha256: "abc".to_string(),
            signature_hex: String::new(),
            min_protocol: "1".to_string(),
            rollout_percent: 100,
            mandatory: false,
        }
    }

    #[test]
    fn needs_update_only_for_newer() {
        assert!(needs_update(None, &dto("0.1.0")));
        assert!(needs_update(Some("0.1.0"), &dto("0.2.0")));
        assert!(!needs_update(Some("0.2.0"), &dto("0.2.0")));
        assert!(!needs_update(Some("0.3.0"), &dto("0.2.0")));
    }

    #[test]
    fn manifest_url_joins_base() {
        assert_eq!(
            manifest_url("https://star.mitsuki.cc/launcher/stable/", "core"),
            "https://star.mitsuki.cc/launcher/stable/core.json"
        );
    }
}
