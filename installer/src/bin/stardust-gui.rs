//! Бинарь GUI-модуля StarDust: мастер установки и тихий апдейтер.
//! Вся логика — в `stardust_installer::gui`; здесь только точка входа и код выхода.

use std::process::ExitCode;

fn main() -> ExitCode {
    let code = stardust_installer::gui::run_gui();
    ExitCode::from(code.clamp(0, 255) as u8)
}
