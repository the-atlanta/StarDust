//! Заглушка мигратора для dev-сборок: упаковка кладёт настоящий
//! `stardust-migrate.exe` в `assets/` до сборки установщика. Пустой файл
//! значит «мигратор не вшит».
//!
//! GUI: компилирует мастер `ui/installer-wizard.slint` (Slint 1.19),
//! шрифты Manrope и логотип встраиваются из `ui/` при компиляции .slint.
//!
//! Payload шелла: env `STARDUST_PAYLOAD_SDAR` для `include_bytes!` в
//! `stardust-archive` — по умолчанию `assets/payload.sdar` (в репозитории
//! лежит минимальный валидный placeholder; упаковка подменяет файл до
//! сборки шелла либо передаёт путь через env). Windows: winres-ресурс
//! (версия/иконка, если `assets/app.ico` уже собран упаковкой) для
//! бинарей пакета, прежде всего archive/gui.

use std::path::{Path, PathBuf};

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
    payload_env();
    embed_windows_resource();
    slint_build::compile("ui/installer-wizard.slint").expect("slint ui");
}

/// Ставит `STARDUST_PAYLOAD_SDAR` (абсолютный путь) для бинаря `stardust-archive`.
/// Внешний override принимается как есть (абсолютный или относительно `installer/`);
/// отсутствующий по умолчанию placeholder пересобирается валидным минимальным SDAR.
fn payload_env() {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR задан cargo"));
    let override_path = std::env::var_os("STARDUST_PAYLOAD_SDAR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let path = match &override_path {
        Some(path) if path.is_absolute() => path.clone(),
        Some(path) => manifest_dir.join(path),
        None => manifest_dir.join("assets/payload.sdar"),
    };
    if !path.exists() {
        if override_path.is_some() {
            panic!(
                "STARDUST_PAYLOAD_SDAR указывает на отсутствующий payload: {}",
                path.display()
            );
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("assets dir для placeholder payload");
        }
        // Тот же минимальный README, что собран pack-archive и закоммичен в assets/.
        let mut writer = stardust_fs::ArchiveWriter::new();
        writer.add_bytes(
            "README",
            "StarDust archive payload placeholder.\nРеальный payload собирается на упаковке релиза (Task 6) и подменяет этот файл до сборки шелла.\n".as_bytes(),
        );
        std::fs::write(&path, writer.finish()).expect("placeholder payload.sdar");
    }
    println!("cargo:rerun-if-env-changed=STARDUST_PAYLOAD_SDAR");
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rustc-env=STARDUST_PAYLOAD_SDAR={}", path.display());
}

/// Windows-ресурс пакета (прежде всего archive/gui; GUI-подсистема шелла
/// задана атрибутом в самом бинаре; ресурс добавляет версию и иконку,
/// когда она собрана упаковкой).
/// Сбой rc.exe не валит сборку: ресурс — косметика, логика шелла не зависит.
#[cfg(windows)]
fn embed_windows_resource() {
    let mut resource = winres::WindowsResource::new();
    resource.set("ProductName", "StarDust");
    resource.set("FileDescription", "StarDust installer");
    resource.set("CompanyName", "StarDust");
    if Path::new("assets/app.ico").exists() {
        resource.set_icon("assets/app.ico");
        println!("cargo:rerun-if-changed=assets/app.ico");
    }
    if let Err(err) = resource.compile() {
        println!("cargo:warning=winres не применился: {err}");
    }
}

#[cfg(not(windows))]
fn embed_windows_resource() {}
