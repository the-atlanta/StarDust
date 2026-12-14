//! Заглушка мигратора для dev-сборок: упаковка кладёт настоящий
//! `stardust-migrate.exe` в `assets/` до сборки установщика. Пустой файл
//! значит «мигратор не вшит».
//!
//! GUI: компилирует мастер `ui/installer-wizard.slint` (Slint 1.19),
//! шрифты Manrope и логотип встраиваются из `ui/` при компиляции .slint.

use std::path::Path;

fn main() {
    let asset = Path::new("assets/stardust-migrate.exe");
    if !asset.exists() {
        std::fs::create_dir_all("assets").expect("assets dir");
        std::fs::write(asset, b"").expect("placeholder migrator");
    }
    println!("cargo:rerun-if-changed=assets/stardust-migrate.exe");
    println!("cargo:rerun-if-changed=ui/installer-wizard.slint");
    println!("cargo:rerun-if-changed=ui/fonts/Manrope-Regular.ttf");
    println!("cargo:rerun-if-changed=ui/fonts/Manrope-Bold.ttf");
    println!("cargo:rerun-if-changed=ui/stardust-logo.svg");
    slint_build::compile("ui/installer-wizard.slint").expect("slint ui");
}
