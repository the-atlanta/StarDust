//! Запуск актуальной версии: ядро рядом с WinUI, ядро для GPUI, ярлыки.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::install::{component_dir, InstallState};
use crate::updater::{ensure_core_by_winui, start_core};
use crate::{InstallError, Result};

pub fn launch(root: &Path, state: &InstallState, client: &str, no_launch: bool) -> Result<()> {
    let Some(version) = state.get(client) else {
        return Err(InstallError::new(
            "installer.missing_component",
            format!("{client} не установлен и не скачался"),
        ));
    };
    let dir = component_dir(root, client, version)?;
    if client == "winui" {
        ensure_core_by_winui(root, state)?;
    } else if let Err(err) = start_core(root, state) {
        eprintln!("Внимание: {err} — запускаем GPUI без ядра, он покажет свой экран");
    }
    if no_launch {
        println!("{client} {} готов к запуску", version);
        return Ok(());
    }
    let exe_name = if client == "gpui" { "stardust-gpui.exe" } else { "StardustApp.exe" };
    let exe = dir.join(exe_name);
    if !exe.exists() {
        return Err(InstallError::new(
            "installer.missing_app",
            format!("в пакете нет {exe_name}"),
        ));
    }
    println!("Запускаем StarDust…");
    Command::new(&exe)
        .current_dir(&dir)
        .spawn()
        .map_err(|e| InstallError::new("installer.launch", format!("запуск: {e}")))?;
    Ok(())
}

#[cfg(windows)]
pub fn create_shortcuts(root: &Path) {
    // PowerShell не раскрывает %VAR%: путь собираем из настоящего значения.
    let desktop = std::env::var("USERPROFILE")
        .map(|up| format!(r"{up}\Desktop"))
        .unwrap_or_else(|_| "Desktop".to_string());
    let make = |exe: &str, lnk: &str| {
        format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut(\"{desktop}\\{lnk}\");\
             $s.TargetPath='{}\\{exe}';$s.WorkingDirectory='{root}';$s.Save()",
            root = root.display()
        )
    };
    let script = format!(
        "{};{}",
        make("StarDust.exe", "StarDust.lnk"),
        make("StarDust-GPUI.exe", "StarDust GPUI.lnk")
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status();
}

#[cfg(not(windows))]
pub fn create_shortcuts(_root: &Path) {}

pub fn default_install_dir() -> PathBuf {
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
