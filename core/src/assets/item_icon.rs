//! Плоские текстуры предметов из ассетов скачанной версии: ищем в
//! assets-индексах инстансов ключ `minecraft:textures/item/<name>.png`
//! и отдаём объект по хэшу как есть. 3D-модели v1 не рендерим.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::AssetSource;
use crate::error::{DomainError, ErrorKind, Result};
use crate::paths::DataPaths;
use crate::ports::file_system::FileSystem;

pub struct IconOutcome {
    pub png: Option<Vec<u8>>,
    pub placeholder: Option<String>,
    pub source: AssetSource,
}

pub struct ItemIconResolver {
    paths: DataPaths,
    fs: Arc<dyn FileSystem>,
    index_cache: Mutex<HashMap<String, HashMap<String, String>>>,
}

fn invalid(code: &'static str) -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, code, false)
}

impl ItemIconResolver {
    pub fn new(paths: DataPaths, fs: Arc<dyn FileSystem>) -> Self {
        Self { paths, fs, index_cache: Mutex::new(HashMap::new()) }
    }

    fn texture_key(item_id: &str) -> Result<String> {
        let trimmed = item_id.trim();
        if trimmed.is_empty() {
            return Err(invalid("assets.bad_item_id"));
        }
        let name = trimmed
            .strip_prefix("minecraft:")
            .unwrap_or(trimmed)
            .strip_suffix(".png")
            .unwrap_or_else(|| trimmed.strip_prefix("minecraft:").unwrap_or(trimmed));
        if name.is_empty() || name.contains("..") || name.starts_with('/') {
            return Err(invalid("assets.bad_item_id"));
        }
        if let Some(texture_path) = name.strip_prefix("textures/item/") {
            return Ok(format!("minecraft:textures/item/{texture_path}.png"));
        }
        Ok(format!("minecraft:textures/item/{name}.png"))
    }

    async fn index_dirs(&self) -> Vec<std::path::PathBuf> {
        let mut dirs = Vec::new();
        let instances = self.paths.instances_dir();
        if let Ok(entries) = self.fs.read_dir(&instances).await {
            for entry in entries {
                dirs.push(instances.join(&entry).join("minecraft").join("assets").join("indexes"));
                dirs.push(instances.join(&entry).join("assets").join("indexes"));
            }
        }
        dirs
    }

    async fn load_index(&self, dir: &std::path::PathBuf, file: &str) -> Option<HashMap<String, String>> {
        let cache_key = dir.join(file).to_string_lossy().into_owned();
        if let Some(hit) = self.index_cache.lock().ok().and_then(|c| c.get(&cache_key).cloned()) {
            return Some(hit);
        }
        let bytes = self.fs.read(&dir.join(file)).await.ok()?;
        let parsed: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        let mut map = HashMap::new();
        if let Some(objects) = parsed.get("objects").and_then(|o| o.as_object()) {
            for (name, spec) in objects {
                if let Some(hash) = spec.get("hash").and_then(|h| h.as_str()) {
                    map.insert(name.clone(), hash.to_string());
                }
            }
        }
        if let Ok(mut cache) = self.index_cache.lock() {
            cache.insert(cache_key, map.clone());
        }
        Some(map)
    }

    pub async fn icon(&self, version: &str, item_id: &str) -> Result<IconOutcome> {
        if version.trim().is_empty() {
            return Err(invalid("assets.bad_version"));
        }
        let key = Self::texture_key(item_id)?;
        for dir in self.index_dirs().await {
            let Ok(files) = self.fs.read_dir(&dir).await else {
                continue;
            };
            for file in files {
                let Some(map) = self.load_index(&dir, &file).await else {
                    continue;
                };
                let Some(hash) = map.get(&key) else {
                    continue;
                };
                if hash.len() < 2 {
                    continue;
                }
                let objects_dir = dir.parent().map(|assets| assets.join("objects"));
                let Some(objects_dir) = objects_dir else { continue };
                let object_path = objects_dir.join(&hash[..2]).join(hash);
                if let Ok(bytes) = self.fs.read(&object_path).await {
                    if !bytes.is_empty() {
                        return Ok(IconOutcome {
                            png: Some(bytes),
                            placeholder: None,
                            source: AssetSource::Cache,
                        });
                    }
                }
            }
        }
        // Текстур предметов в индексе ассетов нет — они внутри jar версии.
        if let Some(png) = super::game_files::item_texture(&self.paths.root, version, item_id) {
            return Ok(IconOutcome { png: Some(png), placeholder: None, source: AssetSource::Cache });
        }
        Ok(IconOutcome {
            png: None,
            placeholder: Some("not_found".to_string()),
            source: AssetSource::Cache,
        })
    }
}
