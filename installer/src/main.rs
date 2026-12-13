//! Бутстрап-установщик StarDust для Windows.
//!
//! Тащит с собой ядро, клиент докачивает с `star.mitsuki.cc` по подписанному
//! манифесту, ставит рядом со старым лаунчером и запускает.

use std::path::{Path, PathBuf};
use std::process::Command;

use stardust_installer::install::{
    current_version, extract_zip, rollback, sha256_matches, switch_current, version_dir,
};
use stardust_installer::manifest::parse_and_verify;
use stardust_installer::{InstallError, Result, DEFAULT_MANIFEST_URL};
use stardust_update_sign::compare_versions;

/// Ядро внутри установщика. Пустой файл-заглушка на dev-сборке: тогда ядро
/// приходит в пакете клиента.
const BUNDLED_CORE: &[u8] = include_bytes!("../assets/stardust-core.exe");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut dir: Option<PathBuf> = None;
    let mut manifest_url = DEFAULT_MANIFEST_URL.to_string();
    let mut check_only = false;
    let mut no_launch = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" if i + 1 < args.len() => {
                dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--manifest-url" if i + 1 < args.len() => {
                manifest_url = args[i + 1].clone();
                i += 2;
            }
            "--check" => {
                check_only = true;
                i += 1;
            }
            "--no-launch" => {
                no_launch = true;
                i += 1;
            }
            other => {
                eprintln!("неизвестный аргумент: {other}");
                std::process::exit(2);
            }
        }
    }
    let root = dir.unwrap_or_else(default_install_dir);
    match run(&root, &manifest_url, check_only, no_launch) {
        Ok(()) => {}
        Err(err) => {
            eprintln!("Ошибка установки: {err}");
            eprintln!("Старый лаунчер не тронут. Можно вернуться в него и написать в поддержку.");
            std::process::exit(1);
        }
    }
}

fn run(root: &Path, manifest_url: &str, check_only: bool, no_launch: bool) -> Result<()> {
    println!("StarDust: установка в {}", root.display());
    std::fs::create_dir_all(root)
        .map_err(|e| InstallError::new("installer.fs", format!("каталог установки: {e}")))?;

    println!("Проверяем канал обновлений…");
    let manifest_bytes = http_get(manifest_url)?;
    let dto = parse_and_verify(&manifest_bytes)?;
    println!("Манифест подписан: версия {}", dto.version);
    if compare_versions(&dto.version, "0.1.0") == std::cmp::Ordering::Less {
        return Err(InstallError::new(
            "installer.bad_version",
            "версия в манифесте недопустимо старая",
        ));
    }
    if check_only {
        println!("Проверка канала: ок");
        return Ok(());
    }
    if current_version(root).as_deref() == Some(dto.version.trim()) {
        println!("Уже установлена версия {} — обновлять нечего", dto.version);
        return launch(root, no_launch);
    }

    println!("Скачиваем клиент…");
    let package = http_get(&dto.url)?;
    if !sha256_matches(&package, &dto.sha256) {
        return Err(InstallError::new(
            "installer.bad_hash",
            "хэш клиента не совпал с подписанным манифестом",
        ));
    }
    let target = version_dir(root, &dto.version)?;
    let staging = root.join(format!("app-{}.staging", dto.version));
    let _ = std::fs::remove_dir_all(&staging);
    println!("Распаковываем…");
    extract_zip(&package, &staging)?;
    if !BUNDLED_CORE.is_empty() {
        let core = staging.join("stardust-core.exe");
        std::fs::write(&core, BUNDLED_CORE)
            .map_err(|e| InstallError::new("installer.fs", format!("ядро: {e}")))?;
        println!("Ядро из установщика: {} байт", BUNDLED_CORE.len());
    }
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&staging, &target)
        .map_err(|e| InstallError::new("installer.fs", format!("фиксация версии: {e}")))?;

    if let Err(err) = switch_current(root, &dto.version) {
        let _ = rollback(root);
        return Err(err);
    }
    println!("Установлено: {}", dto.version);
    create_shortcut(&target);
    launch(root, no_launch)
}

fn launch(root: &Path, no_launch: bool) -> Result<()> {
    if no_launch {
        return Ok(());
    }
    let version = current_version(root).unwrap_or_default();
    let dir = version_dir(root, &version).unwrap_or_else(|_| root.to_path_buf());
    let app = dir.join("StardustApp.exe");
    if !app.exists() {
        return Err(InstallError::new(
            "installer.missing_app",
            "в пакете нет StardustApp.exe",
        ));
    }
    println!("Запускаем StarDust…");
    Command::new(&app)
        .current_dir(&dir)
        .spawn()
        .map_err(|e| InstallError::new("installer.launch", format!("запуск: {e}")))?;
    Ok(())
}

#[cfg(windows)]
fn create_shortcut(app_dir: &Path) {
    let exe = app_dir.join("StardustApp.exe");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut(\"$([Environment]::GetFolderPath('Desktop'))\\StarDust.lnk\");\
         $s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Save()",
        exe.display(),
        app_dir.display()
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status();
}

#[cfg(not(windows))]
fn create_shortcut(_app_dir: &Path) {}

fn http_get(url: &str) -> Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(60))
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

fn default_install_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("StarDust");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/StarDust");
    }
    PathBuf::from("./StarDust")
}
