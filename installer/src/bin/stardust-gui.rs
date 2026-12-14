#![cfg_attr(windows, windows_subsystem = "windows")]

//! Бинарь GUI-модуля StarDust: мастер установки и тихий апдейтер.
//! Вся логика — в `stardust_installer::gui`; здесь только точка входа и код выхода.

use std::process::ExitCode;

fn main() -> ExitCode {
    let code = {
        let _telemetry = stardust_telemetry::init(
            stardust_telemetry::TelemetryConfig::from_env(),
            "gui",
        );
        stardust_installer::gui::run_gui()
    };
    stardust_telemetry::flush_current(std::time::Duration::from_secs(2));
    ExitCode::from(code.clamp(0, 255) as u8)
}
