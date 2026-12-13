//! Заглушка ядра для dev-сборок: упаковка кладёт настоящий `stardust-core.exe`
//! в `assets/` до сборки установщика. Пустой файл значит «ядро в пакете».

use std::path::Path;

fn main() {
    let asset = Path::new("assets/stardust-core.exe");
    if !asset.exists() {
        std::fs::create_dir_all("assets").expect("assets dir");
        std::fs::write(asset, b"").expect("placeholder core");
    }
    println!("cargo:rerun-if-changed=assets/stardust-core.exe");
}
