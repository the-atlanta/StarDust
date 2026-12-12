//! Live-путь ассетов: скины игроков (профиль → signed texture property
//! → PNG с `textures.minecraft.net`, только по пути хэша) с файловым
//! кешем ядра по хэшу текстуры; иконки предметов — item_icon.

mod account;
pub mod game_files;
pub mod item_icon;
mod markup;
pub mod png;

use std::sync::Arc;

use crate::backend::BackendClient;
use crate::error::{DomainError, ErrorKind, Result};
use crate::paths::DataPaths;
use crate::ports::file_system::FileSystem;
use crate::ports::http::{collect_limited, HttpRequest};

#[cfg(test)]
mod tests;

const MAX_TEXTURE_BYTES: u64 = 1024 * 1024;
const LOOKUP_HOST: &str = "api.minecraftservices.com";
const SESSION_HOST: &str = "sessionserver.mojang.com";
pub const TEXTURE_HOST: &str = "textures.minecraft.net";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinModel {
    Classic,
    Slim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetSource {
    Cache,
    Network,
}

pub struct SkinOutcome {
    pub png: Vec<u8>,
    pub model: SkinModel,
    pub cape_png: Option<Vec<u8>>,
    pub source: AssetSource,
}

pub struct LiveAssets {
    backend: Arc<BackendClient>,
    paths: DataPaths,
    fs: Arc<dyn FileSystem>,
    icons: item_icon::ItemIconResolver,
}

fn invalid_input(code: &'static str) -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, code, false)
}

fn not_found(code: &'static str) -> DomainError {
    DomainError::new(ErrorKind::NotFound, code, false)
}

impl LiveAssets {
    pub fn new(backend: Arc<BackendClient>, paths: DataPaths, fs: Arc<dyn FileSystem>) -> Self {
        let icons = item_icon::ItemIconResolver::new(paths.clone(), fs.clone());
        Self { backend, paths, fs, icons }
    }

    fn backend_for(&self, host: &str) -> Arc<BackendClient> {
        self.backend.with_hosts_replaced(vec![host.to_string()])
    }

    async fn get_json(&self, host: &str, url: String) -> Result<serde_json::Value> {
        let backend = self.backend_for(host);
        backend
            .execute_json(
                HttpRequest {
                    method: "GET".to_string(),
                    url,
                    headers: vec![("accept".to_string(), "application/json".to_string())],
                    body: None,
                },
                256 * 1024,
            )
            .await
    }

    async fn resolve_uuid(&self, username: &str) -> Result<String> {
        if username.len() < 3
            || username.len() > 16
            || !username.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(invalid_input("assets.bad_username"));
        }
        tracing::trace!(username, "skin lookup by name");
        let url = format!("https://{LOOKUP_HOST}/minecraft/profile/lookup/name/{username}");
        let value = self.get_json(LOOKUP_HOST, url).await?;
        let id = value
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| not_found("assets.profile_not_found"))?;
        Ok(id.to_string())
    }

    fn undashed_uuid(uuid: &str) -> Result<String> {
        let cleaned: String = uuid.chars().filter(|c| *c != '-').collect();
        if cleaned.len() != 32 || !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(invalid_input("assets.bad_uuid"));
        }
        Ok(cleaned.to_ascii_lowercase())
    }

    /// (skin hash+model, cape hash) из signed texture property.
    async fn texture_refs(&self, undashed_uuid: &str) -> Result<(String, SkinModel, Option<String>)> {
        let url = format!("https://{SESSION_HOST}/session/minecraft/profile/{undashed_uuid}");
        let value = self.get_json(SESSION_HOST, url).await?;
        let encoded = value
            .get("properties")
            .and_then(|p| p.as_array())
            .and_then(|arr| arr.iter().find(|p| p.get("name").and_then(|n| n.as_str()) == Some("textures")))
            .and_then(|p| p.get("value"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| not_found("assets.textures_missing"))?;
        let decoded = base64_decode(encoded).map_err(|_| invalid_input("assets.bad_texture_property"))?;
        let parsed: serde_json::Value =
            serde_json::from_slice(&decoded).map_err(|_| invalid_input("assets.bad_texture_property"))?;
        let textures = parsed
            .get("textures")
            .and_then(|t| t.as_object())
            .ok_or_else(|| not_found("assets.textures_missing"))?;
        let skin = textures
            .get("SKIN")
            .ok_or_else(|| not_found("assets.skin_missing"))?;
        let skin_hash = texture_hash_from_url(skin.get("url").and_then(|u| u.as_str()))?;
        let model = match skin.get("metadata").and_then(|m| m.get("model")).and_then(|m| m.as_str()) {
            Some("slim") => SkinModel::Slim,
            _ => SkinModel::Classic,
        };
        let cape_hash = textures
            .get("CAPE")
            .and_then(|cape| cape.get("url"))
            .and_then(|u| u.as_str())
            .and_then(|u| texture_hash_from_url(Some(u)).ok());
        Ok((skin_hash, model, cape_hash))
    }

    async fn texture_png(&self, hash: &str) -> Result<(Vec<u8>, AssetSource)> {
        let cache_path = self.paths.skins_cache_dir().join(format!("{hash}.png"));
        tracing::trace!(hash, "texture cache probe");
        if self.fs.exists(&cache_path).await {
            if let Ok(bytes) = self.fs.read(&cache_path).await {
                tracing::trace!(hash, path = %cache_path.display(), decision = "cache hit", "texture fetch");
                return Ok((bytes, AssetSource::Cache));
            }
        }
        tracing::trace!(hash, path = %cache_path.display(), decision = "cache miss, fetch network", "texture fetch");
        let backend = self.backend_for(TEXTURE_HOST);
        let response = backend
            .execute(HttpRequest {
                method: "GET".to_string(),
                url: format!("https://{TEXTURE_HOST}/texture/{hash}"),
                headers: vec![],
                body: None,
            })
            .await?;
        if response.status != 200 {
            return Err(crate::backend::classify_http_status(response.status, &response.headers));
        }
        let bytes = collect_limited(response, MAX_TEXTURE_BYTES).await?;
        let _ = self.fs.write_atomic(&cache_path, &bytes, 0o644).await;
        Ok((bytes, AssetSource::Network))
    }

    pub async fn player_skin(
        &self,
        username: Option<&str>,
        uuid: Option<&str>,
        head_only: bool,
    ) -> Result<SkinOutcome> {
        let undashed = match (username, uuid) {
            (Some(_), Some(_)) => return Err(invalid_input("assets.ambiguous_identity")),
            (Some(name), None) => Self::undashed_uuid(&self.resolve_uuid(name).await?)?,
            (None, Some(id)) => Self::undashed_uuid(id)?,
            (None, None) => return Err(invalid_input("assets.identity_required")),
        };
        let (skin_hash, model, cape_hash) = self.texture_refs(&undashed).await?;
        let (mut png, source) = self.texture_png(&skin_hash).await?;
        if head_only {
            png = png::crop_head_png(&png).ok_or_else(|| invalid_input("assets.head_crop_failed"))?;
        }
        let cape_png = match cape_hash {
            Some(hash) => self.texture_png(&hash).await.map(|(bytes, _)| bytes).ok(),
            None => None,
        };
        Ok(SkinOutcome { png, model, cape_png, source })
    }

    pub async fn item_icon(&self, version: &str, item_id: &str) -> Result<item_icon::IconOutcome> {
        self.icons.icon(version, item_id).await
    }
}

/// Валидация URL текстуры: хост строго `textures.minecraft.net`, путь
/// `/texture/<hex>` — клиент/сервер не могут подсунуть другой хост (SSRF).
pub fn texture_hash_from_url(url: Option<&str>) -> Result<String> {
    let url = url.ok_or_else(|| invalid_input("assets.bad_texture_url"))?;
    let parsed = url::Url::parse(url).map_err(|_| invalid_input("assets.bad_texture_url"))?;
    if parsed.host_str() != Some(TEXTURE_HOST) {
        return Err(invalid_input("assets.texture_host_not_allowed"));
    }
    let hash = parsed
        .path()
        .strip_prefix("/texture/")
        .ok_or_else(|| invalid_input("assets.bad_texture_url"))?;
    if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid_input("assets.bad_texture_url"));
    }
    Ok(hash.to_string())
}

fn base64_decode(input: &str) -> std::result::Result<Vec<u8>, ()> {
    fn value_of(byte: u8) -> std::result::Result<u8, ()> {
        match byte {
            b'A'..=b'Z' => Ok(byte - b'A'),
            b'a'..=b'z' => Ok(byte - b'a' + 26),
            b'0'..=b'9' => Ok(byte - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(()),
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                pad += 1;
            } else {
                vals[i] = value_of(b)?;
            }
        }
        let triple = ((u32::from(vals[0]) << 18) | (u32::from(vals[1]) << 12) | (u32::from(vals[2]) << 6) | u32::from(vals[3])).to_be_bytes();
        let keep = 3 - pad.min(2);
        out.extend_from_slice(&triple[1..1 + keep]);
    }
    Ok(out)
}
