//! Запуск актуальной версии: ядро рядом с WinUI, ядро для GPUI, ярлыки.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use stardust_os::{PlatformServices, RealPlatform};

use crate::install::{component_dir, InstallState};
use crate::updater::{ensure_core_by_winui, start_core};
use crate::{InstallError, Result};

pub fn launch(
    root: &Path,
    state: &InstallState,
    client: &str,
    no_launch: bool,
    pipe: bool,
) -> Result<()> {
    let Some(version) = state.get(client) else {
        return Err(InstallError::new(
            "installer.missing_component",
            format!("{client} не установлен и не скачался"),
        ));
    };
    let dir = component_dir(root, client, version)?;
    if client == "winui" {
        ensure_core_by_winui(root, state)?;
    }
    // Апдейтер (как в Discord) стартует всё сам: ядро поднимаем и ждём
    // порт ДО запуска клиента, иначе холодный клиент упирается в дедлайн
    // подключения и показывает «Ядро недоступно» на ровном месте.
    if let Err(err) = start_core(root, state) {
        eprintln!("Внимание: {err} — запускаем {client} без ядра, клиент покажет свой экран");
    }
    if no_launch {
        if !pipe {
            println!("{client} {} готов к запуску", version);
        }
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
    if !pipe {
        println!("Запускаем StarDust…");
    }
    // В pipe-режиме stdout клиента отрезаем от NDJSON-потока установщика;
    // в консоли клиент наследует stdout, как раньше.
    let mut client_cmd = Command::new(&exe);
    client_cmd.current_dir(&dir);
    if pipe {
        client_cmd.stdout(Stdio::null());
    }
    client_cmd
        .spawn()
        .map_err(|e| InstallError::new("installer.launch", format!("запуск: {e}")))?;
    Ok(())
}

/// Ярлыки на рабочем столе: тело живёт в `stardust-os` (таргет — GUI-модуль,
/// режим — аргументом ярлыка), здесь только делегирование.
pub fn create_shortcuts(root: &Path, gui_exe: &Path) {
    RealPlatform::new().create_shortcuts(root, gui_exe);
}

/// Где искать GUI-модуль для ярлыков: `STARDUST_GUI_MODULE`, если задана,
/// иначе сосед `stardust-gui.exe` рядом с текущим exe, если существует.
pub fn resolve_gui_exe(current_exe: &Path) -> Option<PathBuf> {
    gui_exe_from(current_exe, std::env::var("STARDUST_GUI_MODULE").ok())
}

fn gui_exe_from(current_exe: &Path, module_env: Option<String>) -> Option<PathBuf> {
    if let Some(value) = module_env {
        let value = value.trim();
        if !value.is_empty() {
            return Some(PathBuf::from(value));
        }
    }
    let sibling = current_exe.with_file_name("stardust-gui.exe");
    sibling.exists().then_some(sibling)
}

pub fn default_install_dir() -> PathBuf {
    RealPlatform::new().install_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_exe_env_wins_over_sibling() {
        let resolved = gui_exe_from(
            Path::new("/install/StarDust.exe"),
            Some("/staging/modules/stardust-gui.exe".to_string()),
        );
        assert_eq!(
            resolved,
            Some(PathBuf::from("/staging/modules/stardust-gui.exe"))
        );
    }

    #[test]
    fn gui_exe_none_when_no_env_and_no_sibling() {
        let resolved = gui_exe_from(Path::new("/no-such-dir-xyz/StarDust.exe"), None);
        assert_eq!(resolved, None);
    }

    #[test]
    fn gui_exe_sibling_when_it_exists() {
        let dir = std::env::temp_dir().join(format!("stardust-os-test-gui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("создать temp-каталог");
        let sibling = dir.join("stardust-gui.exe");
        std::fs::write(&sibling, b"stub").expect("записать заглушку gui");
        let resolved = gui_exe_from(&dir.join("StarDust.exe"), None);
        assert_eq!(resolved, Some(sibling));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
