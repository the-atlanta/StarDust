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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackKind {
    Shader,
    ResourcePack,
}

impl PackKind {
    pub fn proxy_segment(&self) -> &'static str {
        match self {
            PackKind::Shader => "shaders",
            PackKind::ResourcePack => "resourcepacks",
        }
    }

    pub fn project_type(&self) -> &'static str {
        match self {
            PackKind::Shader => "shader",
            PackKind::ResourcePack => "resourcepack",
        }
    }

    pub fn dir_name(&self) -> &'static str {
        match self {
            PackKind::Shader => "shaderpacks",
            PackKind::ResourcePack => "resourcepacks",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModrinthMode {
    Legacy,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PackSearchHit {
    pub project_id: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub follows: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PackHashes {
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub sha512: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PackFile {
    pub url: String,
    pub filename: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub hashes: PackHashes,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PackVersion {
    pub id: String,
    #[serde(default)]
    pub version_number: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub files: Vec<PackFile>,
}

impl PackVersion {
    /// Primary-файл, иначе первый с URL (как в mods.rs старого admin-сервера).
    pub fn primary_file(&self) -> Option<&PackFile> {
        self.files
            .iter()
            .find(|f| f.primary && !f.url.is_empty())
            .or_else(|| self.files.iter().find(|f| !f.url.is_empty()))
    }
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    hits: Vec<PackSearchHit>,
}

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
mod tests {
    use super::*;
    use crate::backend::AllowlistPolicy;
    use crate::downloader::DownloadPool;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
    use crate::ports::idgen::DeterministicIdGen;
    use sha1::{Digest as _, Sha1};
    use sha2::{Digest as _, Sha512};
    use std::net::IpAddr;

    fn sha1_hex(bytes: &[u8]) -> String {
        Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn sha512_hex(bytes: &[u8]) -> String {
        Sha512::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn setup(fake: FakeHttpClient, mode: ModrinthMode, base: &str) -> (ModrinthClient, Arc<Downloader>, FakeFileSystem) {
        let resolver = FakeDnsResolver::new();
        for host in ["127.0.0.1", "cdn.modrinth.com", "api.modrinth.com"] {
            resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
        }
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec![
                    "127.0.0.1".to_string(),
                    "cdn.modrinth.com".to_string(),
                    "api.modrinth.com".to_string(),
                ],
                allow_private_dev: true,
            },
            Arc::new(resolver),
        ));
        let fs = FakeFileSystem::new();
        let downloader = Arc::new(Downloader::new(
            backend.clone(),
            Arc::new(fs.clone()),
            Arc::new(ManualClock::new(0)),
            Arc::new(DeterministicIdGen::new(1)),
            Arc::new(DownloadPool::new(2)),
        ));
        (
            ModrinthClient::new(backend, base.to_string(), mode),
            downloader,
            fs,
        )
    }

    fn pack_file(url: &str, content: &[u8], with_sha1: bool) -> PackFile {
        PackFile {
            url: url.to_string(),
            filename: "pack.zip".to_string(),
            size: content.len() as u64,
            primary: true,
            hashes: PackHashes {
                sha1: with_sha1.then(|| sha1_hex(content)),
                sha512: Some(sha512_hex(content)),
            },
        }
    }

    #[tokio::test]
    async fn legacy_proxy_search_versions_download_with_sha1() {
        let content = b"shader-pack-bytes";
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/public/shaders/search",
            200,
            vec![],
            vec![br#"{"hits":[{"project_id":"abc12345","slug":"fancy-shaders","title":"Fancy Shaders","description":"nice","icon_url":null,"downloads":123,"follows":4}]}"#.to_vec()],
        );
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/public/shaders/versions",
            200,
            vec![],
            vec![format!(
                r#"[{{"id":"v1","version_number":"1.0","name":"Fancy 1.0","game_versions":["1.21.1"],"loaders":["fabric"],"files":[{{"url":"https://cdn.modrinth.com/data/abc/pack.zip","filename":"pack.zip","size":{},"primary":true,"hashes":{{"sha1":"{}"}}}}]}}]"#,
                content.len(),
                sha1_hex(content)
            )
            .into_bytes()],
        );
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/public/shaders/download",
            200,
            vec![],
            vec![content.to_vec()],
        );
        let (client, downloader, fs) = setup(fake.clone(), ModrinthMode::Legacy, "http://127.0.0.1:8080");

        let hits = client.search(PackKind::Shader, Some("fancy")).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].project_id, "abc12345");

        let versions = client.versions(PackKind::Shader, "abc12345").await.unwrap();
        assert_eq!(versions.len(), 1);
        let file = versions[0].primary_file().expect("primary file").clone();
        assert_eq!(file.url, "https://cdn.modrinth.com/data/abc/pack.zip");

        let dest = PathBuf::from("shaderpacks/pack.zip");
        let outcome = client
            .download_pack(PackKind::Shader, &file, dest.clone(), &downloader)
            .await
            .unwrap();
        assert_eq!(outcome.bytes_written, content.len() as u64);
        assert_eq!(fs.file_bytes(&dest).unwrap(), content);
        let all_requests = fake.requests();
        let download_req = all_requests
            .iter()
            .find(|r| r.url.contains("/public/shaders/download"))
            .expect("прокси-запрос загрузки");
        assert!(
            download_req.url.contains("cdn.modrinth.com"),
            "оригинальный CDN URL в query прокси: {}",
            download_req.url
        );
    }

    #[tokio::test]
    async fn download_rejects_non_cdn_host_without_network() {
        let fake = FakeHttpClient::new();
        let (client, downloader, _fs) =
            setup(fake.clone(), ModrinthMode::Legacy, "http://127.0.0.1:8080");
        let file = pack_file("https://evil.example/x.zip", b"x", true);
        let err = client
            .download_pack(PackKind::Shader, &file, PathBuf::from("shaderpacks/x.zip"), &downloader)
            .await
            .unwrap_err();
        assert_eq!(err.code, "modrinth.host_not_allowed");
        assert!(fake.requests().is_empty(), "сеть не должна дёргаться");
    }

    #[tokio::test]
    async fn download_sha512_only_and_tamper_fails() {
        let content = b"resource-pack-bytes";
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/public/resourcepacks/download",
            200,
            vec![],
            vec![content.to_vec()],
        );
        let (client, downloader, fs) =
            setup(fake.clone(), ModrinthMode::Legacy, "http://127.0.0.1:8080");
        let file = PackFile {
            url: "https://cdn.modrinth.com/data/rp/pack.zip".to_string(),
            filename: "pack.zip".to_string(),
            size: content.len() as u64,
            primary: true,
            hashes: PackHashes { sha1: None, sha512: Some(sha512_hex(content)) },
        };
        let dest = PathBuf::from("resourcepacks/pack.zip");
        client
            .download_pack(PackKind::ResourcePack, &file, dest.clone(), &downloader)
            .await
            .unwrap();
        assert_eq!(fs.file_bytes(&dest).unwrap(), content);

        let mut tampered_file = pack_file("https://cdn.modrinth.com/data/rp/pack.zip", content, false);
        tampered_file.hashes.sha512 = Some(sha512_hex(b"other-bytes!!!"));
        let dest2 = PathBuf::from("resourcepacks/pack2.zip");
        let err = client
            .download_pack(PackKind::ResourcePack, &tampered_file, dest2.clone(), &downloader)
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
        assert!(fs.file_bytes(&dest2).is_none());
    }

    #[tokio::test]
    async fn new_mode_direct_api_paths() {
        let content = b"direct-bytes";
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "https://api.modrinth.com/v2/search",
            200,
            vec![],
            vec![br#"{"hits":[]}"#.to_vec()],
        );
        fake.add_route(
            "GET",
            "https://cdn.modrinth.com/data/direct.zip",
            200,
            vec![],
            vec![content.to_vec()],
        );
        let (client, downloader, fs) =
            setup(fake.clone(), ModrinthMode::New, "https://api.modrinth.com/v2");
        let hits = client.search(PackKind::Shader, None).await.unwrap();
        assert!(hits.is_empty());
        let file = pack_file("https://cdn.modrinth.com/data/direct.zip", content, true);
        let dest = PathBuf::from("shaderpacks/direct.zip");
        client
            .download_pack(PackKind::Shader, &file, dest.clone(), &downloader)
            .await
            .unwrap();
        assert_eq!(fs.file_bytes(&dest).unwrap(), content);
        assert!(
            fake.requests().iter().any(|r| r.url.starts_with("https://api.modrinth.com/v2/search")),
            "New ходит в прямой API: {:?}",
            fake.requests()
        );
    }
}
