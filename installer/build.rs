//! Заглушка мигратора для dev-сборок: упаковка кладёт настоящий
//! `stardust-migrate.exe` в `assets/` до сборки установщика. Пустой файл
//! значит «мигратор не вшит».

use std::path::Path;

fn main() {
    let asset = Path::new("assets/stardust-migrate.exe");
    if !asset.exists() {
        std::fs::create_dir_all("assets").expect("assets dir");
        std::fs::write(asset, b"").expect("placeholder migrator");
    }
    println!("cargo:rerun-if-changed=assets/stardust-migrate.exe");
}
