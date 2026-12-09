//! Modrinth-паки (шейдерпаки/ресурспаки) по образцу старого лаунчера
//! (`old_source/launcher/src-tauri/src/shaders.rs` +
//! `crates/admin-server/src/shaders_public.rs`):
//! - Legacy (дефолт): весь трафик через публичный прокси Admin API
//!   (`{server_url}/public/{shaders|resourcepacks}/{search|versions|download}`),
//!   потому что api.modrinth.com заблокирован DPI в РФ даже через прокси;
//! - New: прямой `https://api.modrinth.com/v2` (когда сервер/доступ готовы).
//! Файлы разрешено брать только с `cdn.modrinth.com` (двойная проверка
//! клиент+сервер в старом коде). Хэши проверяем строже старого лаунчера
//! (там пак качался без верификации): sha1, иначе sha512 из ответа API.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;

use crate::backend::BackendClient;
use crate::downloader::{DownloadPriority, DownloadSpec, Downloader, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::http::HttpRequest;

pub const MODRINTH_ALLOWED_FILE_HOST: &str = "cdn.modrinth.com";
pub const PACK_MAX_BYTES: u64 = 512 * 1024 * 1024;


mod types;
pub use types::*;

pub struct ModrinthClient {
    backend: Arc<BackendClient>,
    base_url: String,
    mode: ModrinthMode,
}

fn valid_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains('\0')
}

impl ModrinthClient {
    /// `base_url`: Legacy — базовый URL Admin API (`{server_url}`),
    /// New — `https://api.modrinth.com/v2`.
    pub fn new(backend: Arc<BackendClient>, base_url: String, mode: ModrinthMode) -> Self {
        Self { backend, base_url: base_url.trim_end_matches('/').to_string(), mode }
    }

    fn validated_project_id(project_id: &str) -> Result<String> {
        let id = project_id.trim();
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(DomainError::new(
                ErrorKind::InvalidInput,
                "modrinth.bad_project_id",
                false,
            ));
        }
        Ok(id.to_string())
    }

    pub async fn search(&self, kind: PackKind, query: Option<&str>) -> Result<Vec<PackSearchHit>> {
        let url = match self.mode {
            ModrinthMode::Legacy => {
                let mut url = format!("{}/public/{}/search", self.base_url, kind.proxy_segment());
                if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
                    let encoded = url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>();
                    url.push_str(&format!("?query={encoded}"));
                }
                url
            }
            ModrinthMode::New => {
                let facets = format!(r#"[["project_type:{}"]]"#, kind.project_type());
                let mut serializer = url::form_urlencoded::Serializer::new(String::new());
                serializer
                    .append_pair("limit", "24")
                    .append_pair("index", "downloads")
                    .append_pair("facets", &facets);
                if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
                    serializer.append_pair("query", q);
                }
                format!("{}/search?{}", self.base_url, serializer.finish())
            }
        };
        let parsed: SearchResponse = self
            .backend
            .execute_json(
                HttpRequest {
                    method: "GET".to_string(),
                    url,
                    headers: vec![],
                    body: None,
                },
                1024 * 1024,
            )
            .await
            .map_err(|e| {
                if e.code == "http.bad_json" {
                    DomainError::new(ErrorKind::IntegrityMismatch, "modrinth.bad_response", false)
                } else {
                    e
                }
            })?;
        Ok(parsed.hits)
    }

    pub async fn versions(&self, kind: PackKind, project_id: &str) -> Result<Vec<PackVersion>> {
        let id = Self::validated_project_id(project_id)?;
        let url = match self.mode {
            ModrinthMode::Legacy => {
                let encoded = url::form_urlencoded::byte_serialize(id.as_bytes()).collect::<String>();
                format!(
                    "{}/public/{}/versions?projectId={encoded}",
                    self.base_url,
                    kind.proxy_segment()
                )
            }
            ModrinthMode::New => format!("{}/project/{id}/version", self.base_url),
        };
        self.backend
            .execute_json(
                HttpRequest {
                    method: "GET".to_string(),
                    url,
                    headers: vec![],
                    body: None,
                },
                4 * 1024 * 1024,
            )
            .await
            .map_err(|e| {
                if e.code == "http.bad_json" {
                    DomainError::new(ErrorKind::IntegrityMismatch, "modrinth.bad_response", false)
                } else {
                    e
                }
            })
    }

    /// Качает файл пака: хост обязан быть cdn.modrinth.com (проверка до сети),
    /// в Legacy — через прокси Admin API, в New — напрямую с CDN.
    pub async fn download_pack(
        &self,
        kind: PackKind,
        file: &PackFile,
        dest_path: PathBuf,
        downloader: &Downloader,
    ) -> Result<crate::downloader::DownloadOutcome> {
        let parsed = url::Url::parse(file.url.trim()).map_err(|_| {
            DomainError::new(ErrorKind::InvalidInput, "modrinth.bad_url", false)
        })?;
        if parsed.host_str() != Some(MODRINTH_ALLOWED_FILE_HOST) {
            return Err(DomainError::new(
                ErrorKind::InvalidInput,
                "modrinth.host_not_allowed",
                false,
            ));
        }
        if !valid_filename(&file.filename) {
            return Err(DomainError::new(
                ErrorKind::InvalidInput,
                "modrinth.bad_filename",
                false,
            ));
        }
        let url = match self.mode {
            ModrinthMode::Legacy => {
                let encoded =
                    url::form_urlencoded::byte_serialize(file.url.trim().as_bytes()).collect::<String>();
                format!(
                    "{}/public/{}/download?url={encoded}",
                    self.base_url,
                    kind.proxy_segment()
                )
            }
            ModrinthMode::New => file.url.trim().to_string(),
        };
        let expected = match (&file.hashes.sha1, &file.hashes.sha512) {
            (Some(sha1), _) => ExpectedHash::Sha1(sha1.clone()),
            (None, Some(sha512)) => ExpectedHash::Sha512(sha512.clone()),
            (None, None) => ExpectedHash::Sha256(String::new()),
        };
        let max_bytes = if file.size > 0 { file.size } else { PACK_MAX_BYTES };
        downloader
            .download(
                DownloadSpec {
                    url,
                    dest_path,
                    expected,
                    max_bytes,
                },
                DownloadPriority::Background,
                &|_| {},
            )
            .await
    }
}

#[cfg(test)]
mod tests;
