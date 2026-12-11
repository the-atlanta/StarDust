//! Перечень файлов-кандидатов и метаданные jar для `external`.

use std::io::{Cursor, Read as _};
use std::path::{Path, PathBuf};

use crate::ports::file_system::FileSystem;

/// (каталог, kind для сервера, имя, путь).
pub(super) type Found = (&'static str, &'static str, String, PathBuf);

async fn files(fs: &dyn FileSystem, dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for name in fs.read_dir(dir).await.unwrap_or_default() {
        let path = dir.join(&name);
        if matches!(fs.metadata(&path).await, Ok(Some(meta)) if !meta.is_dir) {
            out.push((name, path));
        }
    }
    out.sort();
    out
}

/// `*.jar` и `*.jar.dis` из `mods/`.
pub(super) async fn jar_files(fs: &dyn FileSystem, instance: &Path) -> Vec<(String, PathBuf)> {
    let mut out = files(fs, &instance.join("mods")).await;
    out.retain(|(name, _)| {
        let name = name.to_ascii_lowercase();
        name.strip_suffix(".dis").unwrap_or(&name).ends_with(".jar")
    });
    out
}

/// Паки-файлы, не скачанные через лаунчер (`launcher-packs.json`).
/// Каталоги-паки, как в оригинале, не трогаются.
pub(super) async fn pack_files(fs: &dyn FileSystem, instance: &Path, data_dir: &Path) -> Vec<Found> {
    let registry: serde_json::Value = fs
        .read(&data_dir.join("launcher-packs.json"))
        .await
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (dir, kind) in [("resourcepacks", "resourcepack"), ("shaderpacks", "shader")] {
        let known: Vec<String> = registry
            .get(dir.replace("shaderpacks", "shaders"))
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .map(str::to_ascii_lowercase)
            .collect();
        for (name, path) in files(fs, &instance.join(dir)).await {
            let lower = name.to_ascii_lowercase();
            let aux = lower.ends_with(".icon.png")
                || lower.ends_with(".txt")
                || lower.ends_with(".download-")
                || name == ".DS_Store";
            if !aux && !known.contains(&lower) {
                out.push((dir, kind, name, path));
            }
        }
    }
    out
}

#[derive(Default)]
pub(super) struct ModMeta {
    pub mod_id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
}

pub(super) fn mod_meta(jar: &[u8]) -> ModMeta {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(jar)) else {
        return ModMeta::default();
    };
    let mut text = |name: &str| {
        let mut out = String::new();
        archive.by_name(name).ok()?.take(1024 * 1024).read_to_string(&mut out).ok()?;
        Some(out)
    };
    for path in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Some(toml) = text(path) {
            let field = |key: &str| {
                let section = toml.split("[[mods]]").nth(1)?;
                section.lines().find_map(|line| {
                    let (k, v) = line.split_once('=')?;
                    (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
                })
            };
            return ModMeta { mod_id: field("modId"), name: field("displayName"), version: field("version") };
        }
    }
    let json: serde_json::Value =
        text("fabric.mod.json").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let field = |key: &str| json.get(key).and_then(|v| v.as_str()).map(str::to_string);
    ModMeta { mod_id: field("id"), name: field("name"), version: field("version") }
}
