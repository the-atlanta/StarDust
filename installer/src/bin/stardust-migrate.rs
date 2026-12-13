//! Отдельный инструмент миграции старого лаунчера в новое ядро.
//!
//! Установщик только ставит файлы, миграцию делает эта программа:
//! вход (токен — только внутри хранилища ядра) и настройки. Старые файлы
//! не изменяются и не удаляются. Запуск без ядра рядом не нужен:
//! используется та же библиотека ядра, что и в демоне.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use stardust_core::auth::api::AuthApi;
use stardust_core::auth::secret_store::secret_store_for_platform;
use stardust_core::auth::session::SessionActor;
use stardust_core::backend::{AllowlistPolicy, BackendClient, ReqwestHttpClient, SystemDnsResolver};
use stardust_core::operations::OperationRegistry;
use stardust_core::paths::DataPaths;
use stardust_core::ports::clock::SystemClock;
use stardust_core::ports::{FileSystem, RealFileSystem, SystemIdGen};
use stardust_core::settings::{SettingsActor, SettingsPatchDomain};

/// Маппинг старого `settings.json` в патч настроек ядра.
///
/// Переносим только то, чему есть поля в ядре. `skipBuildCheck` (пропуск
/// проверки модов) не переносим никогда — этот режим в новом лаунчере
/// запрещён. Акцент/тема/3d-модель/дебаг — в ядре полей нет, пропускаем.
fn map_legacy_settings(value: &serde_json::Value) -> SettingsPatchDomain {
    let mut patch = SettingsPatchDomain::default();
    if let Some(memory) = value.get("memoryMb").and_then(serde_json::Value::as_u64) {
        patch.memory_mb = Some(memory.min(u32::MAX as u64) as u32);
    }
    if let Some(concurrency) = value.get("downloadConcurrency").and_then(serde_json::Value::as_u64) {
        patch.download_concurrency = Some((concurrency.min(u32::MAX as u64) as u32).clamp(1, 16));
    }
    if let Some(proxy) = value.get("proxyType").and_then(serde_json::Value::as_str) {
        patch.proxy_type = match proxy {
            "system" => Some("system".to_string()),
            "builtin" => Some("builtin".to_string()),
            "builtinSocks" => Some("builtin_socks".to_string()),
            "none" => Some("none".to_string()),
            _ => None,
        };
    }
    if let Some(java) = value.get("javaProvider").and_then(serde_json::Value::as_str) {
        patch.java_provider = match java {
            "auto" | "temurin" | "corretto" | "microsoft" | "zulu" | "system" | "custom" => {
                Some(java.to_string())
            }
            _ => None,
        };
    }
    if let Some(path) = value.get("javaCustomPath").and_then(serde_json::Value::as_str) {
        if !path.trim().is_empty() {
            patch.java_custom_path = Some(Some(path.to_string()));
        }
    }
    if value.get("betaUpdates").and_then(serde_json::Value::as_bool) == Some(true) {
        patch.update_channel = Some("beta".to_string());
    }
    patch
}

fn applied_field_names(patch: &SettingsPatchDomain) -> Vec<&'static str> {
    let mut names = Vec::new();
    if patch.memory_mb.is_some() { names.push("memory_mb"); }
    if patch.download_concurrency.is_some() { names.push("download_concurrency"); }
    if patch.proxy_type.is_some() { names.push("proxy_type"); }
    if patch.java_provider.is_some() { names.push("java_provider"); }
    if patch.java_custom_path.is_some() { names.push("java_custom_path"); }
    if patch.update_channel.is_some() { names.push("update_channel"); }
    names
}

fn default_data_dir() -> PathBuf {
    directories::ProjectDirs::from("com", "stardust", "launcher")
        .map(|dirs| dirs.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("./stardust-data"))
}

fn parse_args() -> Result<(Option<PathBuf>, Option<PathBuf>, bool), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut legacy, mut data, mut dry_run) = (None, None, false);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--legacy-dir" if i + 1 < args.len() => { legacy = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--data-dir" if i + 1 < args.len() => { data = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--dry-run" => { dry_run = true; i += 1; }
            other => return Err(format!("неизвестный аргумент: {other}")),
        }
    }
    Ok((legacy, data, dry_run))
}

fn read_legacy_settings(path: &Path) -> Option<serde_json::Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn run_dry(legacy_dir: &Path) {
    let session = legacy_dir.join("session.json");
    println!("Вход старого лаунчера: {}", if session.exists() { "найден (будет перенесён)" } else { "не найден" });
    match read_legacy_settings(&legacy_dir.join("settings.json")) {
        Some(value) => {
            let names = applied_field_names(&map_legacy_settings(&value));
            println!("Настройки к переносу: {:?}", names);
        }
        None => println!("Настройки старого лаунчера: не найдены или не читаются"),
    }
    println!("Dry-run: ничего не записано.");
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let code = {
        let _telemetry = stardust_telemetry::init(stardust_telemetry::TelemetryConfig::from_env(), "migrator");
        run_migrator().await
    };
    stardust_telemetry::flush_current(std::time::Duration::from_secs(2));
    std::process::exit(code);
}

async fn run_migrator() -> i32 {
    let (legacy_arg, data_arg, dry_run) = match parse_args() {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("{err}");
            return 2;
        }
    };
    let Some(legacy_dir) = legacy_arg.or_else(DataPaths::legacy_launcher_dir) else {
        eprintln!("Не нашёл папку старого лаунчера (ProjectDirs недоступен)");
        return 1;
    };
    if dry_run {
        run_dry(&legacy_dir);
        return 0;
    }
    let data_dir = data_arg
        .or_else(|| std::env::var_os("STARDUST_DATA_DIR").map(PathBuf::from))
        .unwrap_or_else(default_data_dir);

    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let paths = DataPaths::new(data_dir.clone());
    let secret = secret_store_for_platform(fs.clone(), &paths);
    let backend = Arc::new(BackendClient::new(
        Arc::new(ReqwestHttpClient::new()),
        AllowlistPolicy { allowed_hosts: vec![], allow_private_dev: true },
        Arc::new(SystemDnsResolver),
    ));
    let auth = SessionActor::spawn(
        secret,
        AuthApi::legacy(backend),
        fs.clone(),
        paths.clone(),
        Arc::new(SystemClock),
        Arc::new(OperationRegistry::new(Arc::new(SystemIdGen))),
    );

    match auth.import_legacy_session(&legacy_dir).await {
        Ok(true) => println!("Вход: перенесён из старого лаунчера, заново входить не нужно."),
        Ok(false) => println!("Вход: не перенесён (уже есть свой или старого входа нет)."),
        Err(err) => {
            stardust_telemetry::capture_error(&err, "import");
            eprintln!("Вход: ошибка переноса code={}", err.code);
            return 1;
        }
    }

    let settings = SettingsActor::spawn(fs.clone(), paths.settings());
    match fs.read(&legacy_dir.join("settings.json")).await {
        Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Ok(value) => {
                let patch = map_legacy_settings(&value);
                let names = applied_field_names(&patch);
                if names.is_empty() {
                    println!("Настройки: переносить нечего.");
                } else if let Err(err) = settings.patch(patch).await {
                    stardust_telemetry::capture_error(&err, "settings patch");
                    eprintln!("Настройки: ошибка code={}", err.code);
                    return 1;
                } else {
                    println!("Настройки: перенесено полей: {:?}", names);
                }
            }
            Err(_) => println!("Настройки: старый файл не читается, пропущен."),
        },
        Err(_) => println!("Настройки: файл старого лаунчера не найден."),
    }
    println!("Старые файлы не изменены. Новый лаунчер можно запускать.");
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_known_fields_and_drops_unmapped() {
        let old = json!({
            "memoryMb": 8192,
            "downloadConcurrency": 8,
            "proxyType": "builtinSocks",
            "javaProvider": "custom",
            "javaCustomPath": "C:/Java/bin/java.exe",
            "skipBuildCheck": true,
            "autoUpdate": true,
            "betaUpdates": true,
            "accent": "gold",
            "customAccent": "#FF0000",
            "theme": "amoled",
            "show3dModel": false,
            "debugEnabled": true
        });
        let patch = map_legacy_settings(&old);
        assert_eq!(patch.memory_mb, Some(8192));
        assert_eq!(patch.download_concurrency, Some(8));
        assert_eq!(patch.proxy_type.as_deref(), Some("builtin_socks"));
        assert_eq!(patch.java_provider.as_deref(), Some("custom"));
        assert_eq!(patch.java_custom_path, Some(Some("C:/Java/bin/java.exe".to_string())));
        assert_eq!(patch.update_channel.as_deref(), Some("beta"));
        assert_eq!(patch.dynamic_color, None);
        assert_eq!(patch.legacy_design, None);
        assert_eq!(patch.animations, None);
        assert_eq!(patch.preload_disabled_mods, None);
        assert_eq!(patch.jvm_custom_args, None);
        assert_eq!(patch.map_url, None);
    }

    #[test]
    fn skip_build_check_alone_maps_to_empty_patch() {
        let patch = map_legacy_settings(&json!({"skipBuildCheck": true, "disableAllMods": true}));
        assert_eq!(patch, SettingsPatchDomain::default());
    }

    #[test]
    fn clamps_download_concurrency() {
        assert_eq!(
            map_legacy_settings(&json!({"downloadConcurrency": 999})).download_concurrency,
            Some(16)
        );
        assert_eq!(
            map_legacy_settings(&json!({"downloadConcurrency": 0})).download_concurrency,
            Some(1)
        );
    }

    #[test]
    fn unknown_enum_values_are_ignored() {
        let patch = map_legacy_settings(&json!({
            "proxyType": "carrierPigeon",
            "javaProvider": "graalvm",
            "betaUpdates": false
        }));
        assert_eq!(patch.proxy_type, None);
        assert_eq!(patch.java_provider, None);
        assert_eq!(patch.update_channel, None);
    }

    #[test]
    fn missing_and_wrong_typed_fields_stay_empty() {
        assert_eq!(map_legacy_settings(&json!({})), SettingsPatchDomain::default());
        assert_eq!(
            map_legacy_settings(&json!({"memoryMb": "много", "javaCustomPath": 42})),
            SettingsPatchDomain::default()
        );
    }
}
