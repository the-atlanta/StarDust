//! Манифест сборки: доменный тип плана, парсинг/валидация путей и
//! per-instance кэш с TTL (решение №4: ключ включает `server_id`).
//!
//! Режимы доступа (решение владельца №16): `New` — `GET /manifest`
//! нового API с launcher-токеном и If-None-Match; `Legacy` — публичный
//! `GET /manifest` существующего Admin API (без auth и параметров, своя
//! схема JSON) с маппингом в домен — первый рабочий путь на реальной игре.
//!
//! Отступления от сигнатур плана, вынужденные его пробелами:
//! - `ManifestFile.profiles` и `ManifestDependency.version` добавлены
//!   (без них гейт профилей и проверка versionRange невозможны:
//!   в плане поля версии зависимости нет, а профиль фильтрует по тегам файлов).

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::backend::classify_http_status;
use crate::error::{DomainError, ErrorKind, Result};
use crate::paths::{DataPaths, InstanceKey};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::http::{collect_limited, HttpRequest};
use crate::backend::BackendClient;

pub const MANIFEST_FRESH_TTL_MS: i64 = 300_000;
const MAX_MANIFEST_BYTES: u64 = 10 * 1024 * 1024;


mod fetcher;
mod legacy;
mod types;
mod validate;

pub use fetcher::*;
pub use legacy::parse_legacy_manifest;
pub use types::*;
pub use validate::{parse_manifest, validate_manifest_path};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestCache {
    pub fetched_at_ms: i64,
    pub etag: Option<String>,
    pub server_id: String,
    pub manifest: Manifest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestSource {
    Fresh,
    Cached,
}

#[derive(Debug, Clone)]
pub struct ManifestStateInfo {
    pub source: ManifestSource,
    pub fetched_at_ms: i64,
    pub cache_age_ms: u64,
    pub manifest: Manifest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestApiMode {
    Legacy,
    New,
}

/// Источник launcher-токена для манифеста (реализация — `SessionActor`).
#[async_trait]
pub trait ManifestTokenSource: Send + Sync {
    async fn launcher_token(&self) -> Result<Option<String>>;
}

pub struct ManifestFetcher {
    backend: Arc<BackendClient>,
    fs: Arc<dyn FileSystem>,
    paths: DataPaths,
    clock: Arc<dyn Clock>,
    base_url: String,
    token_source: Arc<dyn ManifestTokenSource>,
    mode: ManifestApiMode,
}


#[cfg(test)]
mod tests;
