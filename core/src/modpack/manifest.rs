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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoaderKindDomain {
    Fabric,
    NeoForge,
    Other(String),
}

impl LoaderKindDomain {
    pub fn as_str(&self) -> &str {
        match self {
            LoaderKindDomain::Fabric => "fabric",
            LoaderKindDomain::NeoForge => "neoforge",
            LoaderKindDomain::Other(other) => other,
        }
    }
}

impl Serialize for LoaderKindDomain {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LoaderKindDomain {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "fabric" => LoaderKindDomain::Fabric,
            "neoforge" => LoaderKindDomain::NeoForge,
            other => LoaderKindDomain::Other(other.to_string()),
        })
    }
}

impl Default for LoaderKindDomain {
    fn default() -> Self {
        LoaderKindDomain::Other(String::new())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileSide {
    Client,
    Server,
    Both,
}

impl Default for FileSide {
    fn default() -> Self {
        FileSide::Both
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalModPolicy {
    AuditOnly,
    Block,
    Purge,
}

impl Default for ExternalModPolicy {
    fn default() -> Self {
        ExternalModPolicy::AuditOnly
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestDependency {
    pub mod_id: String,
    #[serde(default)]
    pub version_range: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestFile {
    pub mod_id: String,
    pub path: String,
    /// Прямой URL файла (legacy Admin API отдаёт per-file `/files/<sha1>`).
    /// Пусто в New-контракте без URL — тогда planner строит CDN-URL.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    #[serde(default)]
    pub side: FileSide,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub enabled_by_default: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_enabled_by_default: Option<bool>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub conflicts_with: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<ManifestDependency>,
    #[serde(default)]
    pub profiles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestProfile {
    pub profile_id: String,
    #[serde(default)]
    pub required_tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub build_key: String,
    #[serde(default)]
    pub build_name: String,
    #[serde(default)]
    pub mc_version: String,
    #[serde(default)]
    pub loader: LoaderKindDomain,
    #[serde(default)]
    pub files: Vec<ManifestFile>,
    #[serde(default)]
    pub profiles: Vec<ManifestProfile>,
    #[serde(default)]
    pub cdn_hosts: Vec<String>,
    #[serde(default)]
    pub external_mod_policy: ExternalModPolicy,
    #[serde(default)]
    pub jvm_policy: Option<serde_json::Value>,
}

fn invalid_path() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "manifest.invalid_path", false)
}

/// Валидация пути файла сборки: запрещены пустой, абсолютный (ведущий
/// `/`/`\` или `X:`), сегменты `..`, ведущий сегмент `.`, пустые сегменты,
/// NUL и обратный слеш. Нормализация не выполняется — только отказ.
pub fn validate_manifest_path(path: &str) -> Result<()> {
    if path.is_empty() || path.contains('\0') || path.contains('\\') {
        return Err(invalid_path());
    }
    let bytes = path.as_bytes();
    if bytes[0] == b'/' || bytes[0] == b'\\' {
        return Err(invalid_path());
    }
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(invalid_path());
    }
    for (index, segment) in path.split('/').enumerate() {
        if segment.is_empty() || segment == ".." {
            return Err(invalid_path());
        }
        if index == 0 && segment == "." {
            return Err(invalid_path());
        }
    }
    Ok(())
}

fn check_file_hashes(manifest: &Manifest) -> Result<()> {
    for file in &manifest.files {
        let blake3 = file.blake3.as_deref().filter(|s| !s.is_empty());
        let sha1 = file.sha1.as_deref().filter(|s| !s.is_empty());
        if blake3.is_none() && sha1.is_none() {
            return Err(DomainError::new(
                ErrorKind::InvalidInput,
                "manifest.missing_hash",
                false,
            ));
        }
    }
    Ok(())
}

pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest> {
    let mut manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| {
        DomainError::new(ErrorKind::InvalidInput, "manifest.parse", false)
    })?;
    for file in &mut manifest.files {
        if file.blake3.as_deref() == Some("") {
            file.blake3 = None;
        }
        if file.sha1.as_deref() == Some("") {
            file.sha1 = None;
        }
    }
    check_file_hashes(&manifest)?;
    Ok(manifest)
}

// ---------- Legacy-схема Admin API (old_source/crates/protocol) ----------

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct LegacyLoader {
    minecraft: String,
    kind: String,
    #[serde(default)]
    #[allow(dead_code)]
    version: String,
}

#[derive(Debug, Deserialize)]
struct LegacyFile {
    path: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    sha1: String,
    #[serde(default)]
    size: u64,
    #[serde(default = "legacy_side_both")]
    side: String,
    #[serde(default)]
    #[allow(dead_code)]
    kind: String,
    #[serde(default = "default_true")]
    overwrite: bool,
    #[serde(default)]
    optional: bool,
    #[serde(default = "default_true", rename = "enabledByDefault")]
    enabled_by_default: bool,
    #[serde(default, rename = "modId")]
    mod_id: Option<String>,
    #[serde(default, rename = "conflictsWith")]
    conflicts_with: Vec<String>,
    #[serde(default)]
    profiles: Vec<String>,
}

fn legacy_side_both() -> String {
    "both".to_string()
}

#[derive(Debug, Default, Deserialize)]
struct LegacyExternalPolicy {
    #[serde(default, rename = "blockRules")]
    block_rules: Vec<serde_json::Value>,
    #[serde(default, rename = "purgeExternal")]
    purge_external: bool,
}

#[derive(Debug, Deserialize)]
struct LegacyModProfile {
    key: String,
}

#[derive(Debug, Deserialize)]
struct LegacyManifestRaw {
    #[serde(default, rename = "buildId")]
    build_id: Option<i64>,
    #[serde(default, rename = "name")]
    build_name: String,
    version: String,
    loader: LegacyLoader,
    #[serde(default)]
    files: Vec<LegacyFile>,
    #[serde(default, rename = "externalModPolicy")]
    external_mod_policy: Option<LegacyExternalPolicy>,
    #[serde(default, rename = "modProfiles")]
    mod_profiles: Vec<LegacyModProfile>,
}

/// Маппинг legacy-манифеста Admin API в домен плана. `server_id`/`channel`
/// берутся из запроса (в legacy их нет), build_key — buildId или version.
pub fn parse_legacy_manifest(
    bytes: &[u8],
    key: &InstanceKey,
    channel: &str,
) -> Result<Manifest> {
    let raw: LegacyManifestRaw = serde_json::from_slice(bytes).map_err(|_| {
        DomainError::new(ErrorKind::InvalidInput, "manifest.parse", false)
    })?;
    let loader = match raw.loader.kind.to_lowercase().as_str() {
        "fabric" => LoaderKindDomain::Fabric,
        "neoforge" => LoaderKindDomain::NeoForge,
        other => LoaderKindDomain::Other(other.to_string()),
    };
    let mut cdn_hosts = BTreeSet::new();
    let mut files = Vec::with_capacity(raw.files.len());
    for legacy in &raw.files {
        if let Ok(parsed) = url::Url::parse(&legacy.url) {
            if let Some(host) = parsed.host_str() {
                cdn_hosts.insert(host.to_string());
            }
        }
        let side = match legacy.side.to_lowercase().as_str() {
            "client" => FileSide::Client,
            "server" => FileSide::Server,
            "both" => FileSide::Both,
            _ => {
                return Err(DomainError::new(
                    ErrorKind::InvalidInput,
                    "manifest.parse",
                    false,
                ))
            }
        };
        files.push(ManifestFile {
            mod_id: legacy
                .mod_id
                .clone()
                .unwrap_or_else(|| legacy.path.clone()),
            path: legacy.path.clone(),
            url: legacy.url.clone(),
            size: legacy.size,
            blake3: None,
            sha1: if legacy.sha1.is_empty() {
                None
            } else {
                Some(legacy.sha1.clone())
            },
            side,
            optional: legacy.optional,
            enabled_by_default: legacy.enabled_by_default,
            platform_enabled_by_default: None,
            overwrite: legacy.overwrite,
            conflicts_with: legacy.conflicts_with.clone(),
            dependencies: Vec::new(),
            profiles: legacy.profiles.clone(),
        });
    }
    let external_mod_policy = match &raw.external_mod_policy {
        Some(policy) if policy.purge_external => ExternalModPolicy::Purge,
        Some(policy) if !policy.block_rules.is_empty() => ExternalModPolicy::Block,
        _ => ExternalModPolicy::AuditOnly,
    };
    let manifest = Manifest {
        server_id: key.server_id.clone(),
        channel: channel.to_string(),
        build_key: raw
            .build_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| raw.version.clone()),
        build_name: raw.build_name.clone(),
        mc_version: raw.loader.minecraft.clone(),
        loader,
        files,
        profiles: raw
            .mod_profiles
            .iter()
            .map(|p| ManifestProfile {
                profile_id: p.key.clone(),
                required_tags: Vec::new(),
            })
            .collect(),
        cdn_hosts: cdn_hosts.into_iter().collect(),
        external_mod_policy,
        jvm_policy: None,
    };
    check_file_hashes(&manifest)?;
    Ok(manifest)
}

// ---------- Кэш и fetcher ----------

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

impl ManifestFetcher {
    pub fn new(
        backend: Arc<BackendClient>,
        fs: Arc<dyn FileSystem>,
        paths: DataPaths,
        clock: Arc<dyn Clock>,
        base_url: String,
        token_source: Arc<dyn ManifestTokenSource>,
        mode: ManifestApiMode,
    ) -> Self {
        Self {
            backend,
            fs,
            paths,
            clock,
            base_url,
            token_source,
            mode,
        }
    }

    fn validate_key(key: &InstanceKey) -> Result<()> {
        InstanceKey::validate_segment(&key.server_id)?;
        InstanceKey::validate_segment(&key.build_key)?;
        InstanceKey::validate_segment(&key.loader)?;
        Ok(())
    }

    async fn read_cache(&self, key: &InstanceKey) -> Option<ManifestCache> {
        let bytes = self.fs.read(&self.paths.manifest_cache(key)).await.ok()?;
        // Битый кэш — регенерируем сеть: nullopt, а не тихий полу-результат.
        serde_json::from_slice::<ManifestCache>(&bytes).ok()
    }

    fn state_info(&self, source: ManifestSource, cache: &ManifestCache) -> ManifestStateInfo {
        let age = (self.clock.now_ms() - cache.fetched_at_ms).max(0) as u64;
        ManifestStateInfo {
            source,
            fetched_at_ms: cache.fetched_at_ms,
            cache_age_ms: age,
            manifest: cache.manifest.clone(),
        }
    }

    async fn write_cache(&self, key: &InstanceKey, cache: &ManifestCache) -> Result<()> {
        let bytes = serde_json::to_vec(cache).expect("ManifestCache сериализуется");
        self.fs
            .write_atomic(&self.paths.manifest_cache(key), &bytes, 0o600)
            .await
    }

    pub async fn state(&self, key: &InstanceKey) -> Result<Option<ManifestStateInfo>> {
        Self::validate_key(key)?;
        Ok(match self.read_cache(key).await {
            Some(cache) => Some(self.state_info(ManifestSource::Cached, &cache)),
            None => None,
        })
    }

    pub async fn fetch(&self, key: &InstanceKey, channel: &str) -> Result<ManifestStateInfo> {
        Self::validate_key(key)?;
        let cached = self.read_cache(key).await;
        let cached_for_channel = cached
            .as_ref()
            .filter(|c| c.manifest.channel == channel && c.server_id == key.server_id);

        // Legacy-манифест публичен: токен не требуется и не отправляется.
        let token: Option<String> = if self.mode == ManifestApiMode::New {
            match self.token_source.launcher_token().await {
                Ok(token) => match token {
                    Some(token) => Some(token),
                    None => {
                        return match cached_for_channel {
                            Some(cache) => Ok(self.state_info(ManifestSource::Cached, &cache)),
                            None => Err(DomainError::new(
                                ErrorKind::Unauthorized,
                                "modpack.no_token",
                                false,
                            )),
                        }
                    }
                },
                Err(err) => {
                    return match cached_for_channel {
                        Some(cache) => Ok(self.state_info(ManifestSource::Cached, &cache)),
                        None => Err(err),
                    }
                }
            }
        } else {
            None
        };

        let (url, headers) = match self.mode {
            ManifestApiMode::New => {
                let query = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("server_id", &key.server_id)
                    .append_pair("channel", channel)
                    .finish();
                let mut headers = vec![(
                    "authorization".to_string(),
                    format!("Bearer {}", token.clone().unwrap_or_default()),
                )];
                if let Some(etag) =
                    cached_for_channel.as_ref().and_then(|c| c.etag.clone())
                {
                    headers.push(("if-none-match".to_string(), etag));
                }
                (
                    format!("{}/manifest?{query}", self.base_url.trim_end_matches('/')),
                    headers,
                )
            }
            ManifestApiMode::Legacy => {
                let mut headers = vec![];
                if let Some(etag) =
                    cached_for_channel.as_ref().and_then(|c| c.etag.clone())
                {
                    headers.push(("if-none-match".to_string(), etag));
                }
                (
                    format!("{}/manifest", self.base_url.trim_end_matches('/')),
                    headers,
                )
            }
        };

        let req = HttpRequest {
            method: "GET".to_string(),
            url,
            headers,
            body: None,
        };
        let resp = match self.backend.execute(req).await {
            Ok(resp) => resp,
            Err(err) => {
                return match cached_for_channel {
                    Some(cache) => Ok(self.state_info(ManifestSource::Cached, &cache)),
                    None => Err(err),
                }
            }
        };
        let status = resp.status;
        let resp_headers = resp.headers.clone();
        if status == 304 {
            return match cached_for_channel {
                Some(cache_ref) => {
                    let mut cache = cache_ref.clone();
                    cache.fetched_at_ms = self.clock.now_ms();
                    self.write_cache(key, &cache).await?;
                    Ok(self.state_info(ManifestSource::Fresh, &cache))
                }
                None => Err(classify_http_status(status, &resp_headers)),
            };
        }
        if !(200..300).contains(&status) {
            let err = classify_http_status(status, &resp_headers);
            // Сеть/5xx с кэшем — честный Cached; прочие статусы пробрасываем.
            if err.kind == ErrorKind::NetworkTransient {
                if let Some(cache) = cached_for_channel {
                    return Ok(self.state_info(ManifestSource::Cached, &cache));
                }
            }
            return Err(err);
        }
        let bytes = collect_limited(resp, MAX_MANIFEST_BYTES).await;
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(err) => {
                return match cached_for_channel {
                    Some(cache) => Ok(self.state_info(ManifestSource::Cached, &cache)),
                    None => Err(err),
                }
            }
        };
        let manifest = match self.mode {
            ManifestApiMode::New => parse_manifest(&bytes)?,
            ManifestApiMode::Legacy => parse_legacy_manifest(&bytes, key, channel)?,
        };
        if self.mode == ManifestApiMode::New {
            if !manifest.server_id.is_empty() && manifest.server_id != key.server_id {
                return Err(DomainError::new(
                    ErrorKind::IntegrityMismatch,
                    "manifest.server_mismatch",
                    false,
                ));
            }
            if !manifest.channel.is_empty() && manifest.channel != channel {
                return Err(DomainError::new(
                    ErrorKind::IntegrityMismatch,
                    "manifest.server_mismatch",
                    false,
                ));
            }
        }
        let etag = resp_headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("etag"))
            .map(|(_, value)| value.clone());
        // Нормализуем server_id/channel в хранимом манифесте (legacy их не шлёт).
        let mut manifest = manifest;
        if manifest.server_id.is_empty() {
            manifest.server_id = key.server_id.clone();
        }
        if manifest.channel.is_empty() {
            manifest.channel = channel.to_string();
        }
        let cache = ManifestCache {
            fetched_at_ms: self.clock.now_ms(),
            etag,
            server_id: key.server_id.clone(),
            manifest,
        };
        self.write_cache(key, &cache).await?;
        Ok(self.state_info(ManifestSource::Fresh, &cache))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use crate::backend::AllowlistPolicy;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};

    struct StubToken(Option<String>, bool);

    #[async_trait]
    impl ManifestTokenSource for StubToken {
        async fn launcher_token(&self) -> Result<Option<String>> {
            if self.1 {
                Err(DomainError::new(ErrorKind::NetworkTransient, "net.down", true))
            } else {
                Ok(self.0.clone())
            }
        }
    }

    fn key() -> InstanceKey {
        InstanceKey {
            server_id: "srv1".to_string(),
            build_key: "buildA".to_string(),
            loader: "fabric".to_string(),
        }
    }

    fn manifest_json(etag_body: bool) -> Vec<u8> {
        let _ = etag_body;
        br#"{"server_id":"srv1","channel":"stable","build_key":"buildA","build_name":"Pack","mc_version":"1.21.1","loader":"fabric","files":[{"mod_id":"sodium","path":"mods/sodium.jar","size":10,"blake3":"abc123","side":"client","optional":true,"enabled_by_default":true,"overwrite":true}],"profiles":[],"cdn_hosts":["cdn.example"],"external_mod_policy":"audit_only"}"#.to_vec()
    }

    fn fetcher(
        fake: FakeHttpClient,
        fs: Arc<FakeFileSystem>,
        clock: Arc<ManualClock>,
        token: Option<&str>,
        token_fails: bool,
        mode: ManifestApiMode,
    ) -> ManifestFetcher {
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec!["cdn.example".to_string(), "127.0.0.1".to_string()],
                allow_private_dev: true,
            },
            Arc::new(FakeDnsResolver::new()),
        ));
        ManifestFetcher::new(
            backend,
            fs,
            DataPaths::new(PathBuf::from("data")),
            clock,
            "http://127.0.0.1:8080".to_string(),
            Arc::new(StubToken(token.map(|s| s.to_string()), token_fails)),
            mode,
        )
    }

    #[test]
    fn parse_ignores_unknown_fields_and_other_loader() {
        let manifest = parse_manifest(
            br#"{"server_id":"s","channel":"stable","build_key":"b","loader":"quilt","unknown_field":42,"files":[{"mod_id":"m","path":"mods/m.jar","sha1":"deadbeef","side":"both","unknown":1}]}"#,
        )
        .unwrap();
        assert_eq!(manifest.loader, LoaderKindDomain::Other("quilt".to_string()));
        assert_eq!(manifest.external_mod_policy, ExternalModPolicy::AuditOnly);
    }

    #[test]
    fn parse_missing_hash_and_bad_json_errors() {
        let err = parse_manifest(
            br#"{"files":[{"mod_id":"m","path":"mods/m.jar","side":"both"}]}"#,
        )
        .unwrap_err();
        assert_eq!(err.code, "manifest.missing_hash");
        let err = parse_manifest(b"{not json").unwrap_err();
        assert_eq!(err.code, "manifest.parse");
    }

    #[tokio::test]
    async fn second_fetch_with_etag_sends_conditional_request() {
        let fake = FakeHttpClient::new();
        fake.add_route_sequence(
            "GET",
            "http://127.0.0.1:8080/manifest",
            vec![
                (
                    200,
                    vec![("etag".to_string(), "W/\"v1\"".to_string())],
                    vec![manifest_json(false)],
                ),
                (304, vec![], vec![]),
            ],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let clock = Arc::new(ManualClock::new(1_000));
        let fetcher = fetcher(fake.clone(), fs, clock.clone(), Some("tok"), false, ManifestApiMode::New);

        let first = fetcher.fetch(&key(), "stable").await.unwrap();
        assert_eq!(first.source, ManifestSource::Fresh);
        clock.advance_ms(60_000);
        let second = fetcher.fetch(&key(), "stable").await.unwrap();
        assert_eq!(second.source, ManifestSource::Fresh);
        assert_eq!(second.cache_age_ms, 0, "304 обновляет fetched_at_ms");

        let requests = fake.requests();
        assert_eq!(requests.len(), 2, "1 полный + 1 условный запрос");
        assert!(
            requests[1]
                .headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("if-none-match") && v == "W/\"v1\""),
            "второй запрос обязан быть условным: {:?}",
            requests[1].headers
        );
        assert_eq!(first.manifest.build_key, "buildA");
    }

    #[tokio::test]
    async fn network_down_with_cache_returns_cached_with_age() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/manifest",
            200,
            vec![],
            vec![manifest_json(true)],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let clock = Arc::new(ManualClock::new(1_000));
        let online = fetcher(fake.clone(), fs.clone(), clock.clone(), Some("tok"), false, ManifestApiMode::New);
        let _ = online.fetch(&key(), "stable").await.unwrap();

        clock.advance_ms(120_000);
        let offline = fetcher(fake, fs, clock, None, true, ManifestApiMode::New);
        let info = offline.fetch(&key(), "stable").await.unwrap();
        assert_eq!(info.source, ManifestSource::Cached);
        assert_eq!(info.cache_age_ms, 120_000);
    }

    #[tokio::test]
    async fn network_down_without_cache_is_network_transient() {
        let fake = FakeHttpClient::new();
        let fs = Arc::new(FakeFileSystem::new());
        let fetcher = fetcher(
            fake,
            fs,
            Arc::new(ManualClock::new(0)),
            None,
            true,
            ManifestApiMode::New,
        );
        let err = fetcher.fetch(&key(), "stable").await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::NetworkTransient);
    }

    #[tokio::test]
    async fn cache_of_other_instance_key_is_not_mixed() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/manifest",
            200,
            vec![],
            vec![manifest_json(true)],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let clock = Arc::new(ManualClock::new(1_000));
        let online = fetcher(fake.clone(), fs.clone(), clock.clone(), Some("tok"), false, ManifestApiMode::New);
        let _ = online.fetch(&key(), "stable").await.unwrap();

        let other = InstanceKey {
            server_id: "srv2".to_string(),
            build_key: "buildA".to_string(),
            loader: "fabric".to_string(),
        };
        assert!(online.state(&other).await.unwrap().is_none());
        let offline = fetcher(fake, fs, clock, None, true, ManifestApiMode::New);
        let err = offline.fetch(&other, "stable").await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::NetworkTransient);
    }

    #[tokio::test]
    async fn no_token_and_no_cache_is_unauthorized() {
        let fake = FakeHttpClient::new();
        let fetcher = fetcher(
            fake,
            Arc::new(FakeFileSystem::new()),
            Arc::new(ManualClock::new(0)),
            None,
            false,
            ManifestApiMode::New,
        );
        let err = fetcher.fetch(&key(), "stable").await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Unauthorized);
    }

    #[tokio::test]
    async fn legacy_manifest_maps_public_endpoint_without_token() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/manifest",
            200,
            vec![],
            vec![br#"{"buildId":42,"name":"Legacy Pack","version":"2026.1","loader":{"minecraft":"1.21.1","kind":"fabric","version":"0.16"},"files":[{"path":"mods/sodium.jar","url":"https://cdn.example/files/sodium.jar","sha1":"abc123","size":10,"side":"client","kind":"mod","overwrite":true,"optional":true,"enabledByDefault":false,"modId":"sodium","conflictsWith":[],"profiles":["perf"]}],"externalModPolicy":{"allowlist":[],"blockRules":[],"purgeExternal":false},"modProfiles":[{"key":"perf","name":"Performance"}]}"#.to_vec()],
        );
        let fetcher = fetcher(
            fake,
            Arc::new(FakeFileSystem::new()),
            Arc::new(ManualClock::new(0)),
            None,
            false,
            ManifestApiMode::Legacy,
        );
        let info = fetcher.fetch(&key(), "stable").await.unwrap();
        assert_eq!(info.manifest.loader, LoaderKindDomain::Fabric);
        assert_eq!(info.manifest.build_key, "42");
        assert_eq!(info.manifest.server_id, "srv1");
        assert_eq!(info.manifest.files[0].mod_id, "sodium");
        assert_eq!(info.manifest.files[0].sha1.as_deref(), Some("abc123"));
        assert!(!info.manifest.files[0].enabled_by_default);
        assert_eq!(info.manifest.files[0].profiles, vec!["perf".to_string()]);
        assert_eq!(info.manifest.profiles.len(), 1);
    }
}
