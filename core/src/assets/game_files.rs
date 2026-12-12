//! То, что уже лежит в скачанной игре: русские названия предметов
//! (`ru_ru.json` из индекса ассетов) и их плоские текстуры (из jar версии).
//! Только чтение; нет файлов — нет ответа.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const LANG_KEY: &str = "minecraft/lang/ru_ru.json";
const MAX_TEXTURE: u64 = 256 * 1024;

/// Папки установленных инстансов: `instances/<сервер>/<сборка>/<лоадер>`.
fn instance_dirs(root: &Path) -> Vec<PathBuf> {
    let mut level = vec![root.join("instances")];
    for _ in 0..3 {
        level = level
            .iter()
            .filter_map(|dir| std::fs::read_dir(dir).ok())
            .flatten()
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.is_dir())
            .collect();
    }
    level
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default()
}

fn json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn load_names(root: &Path) -> Option<HashMap<String, String>> {
    for instance in instance_dirs(root) {
        let assets = instance.join("assets");
        for index in files_in(&assets.join("indexes")) {
            let Some(hash) = json(&index)
                .and_then(|v| v["objects"][LANG_KEY]["hash"].as_str().map(str::to_string))
                .filter(|h| h.len() > 2 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            else {
                continue;
            };
            let Some(lang) = json(&assets.join("objects").join(&hash[..2]).join(&hash)) else {
                continue;
            };
            let Some(map) = lang.as_object() else { continue };
            return Some(
                map.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                    .collect(),
            );
        }
    }
    None
}

fn short(item_id: &str) -> Option<&str> {
    let name = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    let ok = !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    ok.then_some(name)
}

/// Русское название предмета или блока; пусто, если игра ещё не скачана.
pub fn item_name(root: &Path, item_id: &str) -> String {
    static NAMES: OnceLock<HashMap<String, String>> = OnceLock::new();
    let Some(id) = short(item_id) else { return String::new() };
    let names = match NAMES.get() {
        Some(names) => names,
        None => match load_names(root) {
            Some(loaded) => NAMES.get_or_init(|| loaded),
            None => return String::new(),
        },
    };
    ["item", "block"]
        .iter()
        .find_map(|kind| names.get(&format!("{kind}.minecraft.{id}")))
        .cloned()
        .unwrap_or_default()
}

/// PNG предмета из jar версии: сначала `textures/item`, затем `textures/block`.
pub fn item_texture(root: &Path, version: &str, item_id: &str) -> Option<Vec<u8>> {
    let id = short(item_id)?;
    if version.is_empty() || version.contains(['/', '\\']) || version.contains("..") {
        return None;
    }
    let jar = instance_dirs(root)
        .into_iter()
        .map(|dir| dir.join("versions").join(version).join(format!("{version}.jar")))
        .find(|path| path.is_file())?;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar).ok()?).ok()?;
    let candidates = [
        format!("item/{id}"),
        format!("block/{id}"),
        format!("block/{id}_front"),
        format!("block/{id}_side"),
        format!("item/{id}_00"),
    ];
    for candidate in candidates {
        let Ok(file) = archive.by_name(&format!("assets/minecraft/textures/{candidate}.png")) else {
            continue;
        };
        let mut bytes = Vec::new();
        file.take(MAX_TEXTURE).read_to_end(&mut bytes).ok()?;
        return Some(bytes);
    }
    None
}
