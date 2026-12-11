use super::*;
use super::paths::{library_rel_path, native_classifier, sha1_hex};
use futures_util::stream::{self, StreamExt as _, TryStreamExt as _};

#[derive(Debug, serde::Deserialize)]
struct VersionManifest {
    versions: Vec<ManifestVersionEntry>,
}

#[derive(Debug, serde::Deserialize)]
struct ManifestVersionEntry {
    id: String,
    url: String,
}

#[derive(Debug, serde::Deserialize)]
struct AssetsIndex {
    objects: BTreeMap<String, AssetObject>,
}

#[derive(Debug, serde::Deserialize)]
struct AssetObject {
    hash: String,
    #[serde(default)]
    size: u64,
}

pub struct MinecraftCatalog {
    backend: Arc<BackendClient>,
    downloader: Arc<Downloader>,
    fs: Arc<dyn FileSystem>,
}

const MAX_VERSION_JSON_BYTES: u64 = 10 * 1024 * 1024;
const MAX_ASSETS: usize = 10_000;
const PARALLEL_ASSETS: usize = 16;

impl MinecraftCatalog {
    pub fn new(
        backend: Arc<BackendClient>,
        downloader: Arc<Downloader>,
        fs: Arc<dyn FileSystem>,
    ) -> Self {
        Self { backend, downloader, fs }
    }

    async fn fetch_bytes(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>> {
        let resp = self
            .backend
            .execute(crate::ports::http::HttpRequest {
                method: "GET".to_string(),
                url: url.to_string(),
                headers: vec![],
                body: None,
            })
            .await?;
        let status = resp.status;
        let headers = resp.headers.clone();
        let bytes = crate::ports::http::collect_limited(resp, max_bytes).await?;
        if !(200..300).contains(&status) {
            return Err(classify_http_status(status, &headers));
        }
        Ok(bytes)
    }

    pub async fn version_json(&self, mc_version: &str, dest_dir: &Path) -> Result<VersionJson> {
        let cache_path = dest_dir
            .join("versions")
            .join(mc_version)
            .join(format!("{mc_version}.json"));
        if self.fs.exists(&cache_path).await {
            let bytes = self.fs.read(&cache_path).await?;
            return parse_version_json(&bytes);
        }
        let manifest: VersionManifest = serde_json::from_slice(
            &self
                .fetch_bytes(
                    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
                    MAX_VERSION_JSON_BYTES,
                )
                .await?,
        )
        .map_err(|_| DomainError::new(ErrorKind::IntegrityMismatch, "catalog.bad_version_manifest", false))?;
        let entry = manifest
            .versions
            .into_iter()
            .find(|v| v.id == mc_version)
            .ok_or_else(|| DomainError::new(ErrorKind::NotFound, "catalog.version_not_found", false))?;
        let bytes = self.fetch_bytes(&entry.url, MAX_VERSION_JSON_BYTES).await?;
        let parsed = parse_version_json(&bytes)?;
        if let Some(parent) = cache_path.parent() {
            let _ = self.fs.create_private_dir(parent).await;
        }
        self.fs.write_atomic(&cache_path, &bytes, 0o600).await?;
        Ok(parsed)
    }

    async fn download_hashed(
        &self,
        url: String,
        dest: PathBuf,
        sha1: &str,
        size: u64,
    ) -> Result<()> {
        if let Some(parent) = dest.parent() {
            let _ = self.fs.create_private_dir(parent).await;
        }
        let expected = if sha1.is_empty() {
            ExpectedHash::Sha256(String::new())
        } else {
            ExpectedHash::Sha1(sha1.to_string())
        };
        let max_bytes = if size > 0 { size } else { 512 * 1024 * 1024 };
        self.downloader
            .download(
                DownloadSpec { url, dest_path: dest, expected, max_bytes },
                DownloadPriority::Launch,
                &|_| {},
            )
            .await?;
        Ok(())
    }

    pub async fn ensure_libraries(
        &self,
        v: &VersionJson,
        dest_dir: &Path,
    ) -> Result<Vec<PathBuf>> {
        let mut classpath = Vec::new();
        for lib in &v.libraries {
            let classifier = native_classifier(lib);
            let rel = library_rel_path(lib, classifier.as_deref());
            let dest = dest_dir.join("libraries").join(&rel);
            let already_ok = if self.fs.exists(&dest).await && !lib.sha1.is_empty() {
                if let Ok(bytes) = self.fs.read(&dest).await {
                    sha1_hex(&bytes) == lib.sha1
                } else {
                    false
                }
            } else {
                false
            };
            if !already_ok {
                let url = if lib.url.is_empty() {
                    format!("https://libraries.minecraft.net/{rel}")
                } else {
                    lib.url.clone()
                };
                self.download_hashed(url, dest.clone(), &lib.sha1, lib.size).await?;
            }
            if classifier.is_none() {
                classpath.push(dest);
            }
        }
        Ok(classpath)
    }

    /// `versions/<id>/<id>.jar` — сама игра; без него классpath неполон.
    pub async fn ensure_client(&self, v: &VersionJson, dest_dir: &Path) -> Result<Option<PathBuf>> {
        let Some(client) = &v.client else {
            return Ok(None);
        };
        let dest = dest_dir.join("versions").join(&v.id).join(format!("{}.jar", v.id));
        let present = matches!(
            self.fs.metadata(&dest).await,
            Ok(Some(meta)) if meta.size == client.size
        );
        if !present {
            self.download_hashed(client.url.clone(), dest.clone(), &client.sha1, client.size)
                .await?;
        }
        Ok(Some(dest))
    }

    pub async fn ensure_assets(&self, v: &VersionJson, dest_dir: &Path) -> Result<()> {
        if v.assets_index_url.is_empty() {
            return Ok(());
        }
        let bytes = self.fetch_bytes(&v.assets_index_url, MAX_VERSION_JSON_BYTES).await?;
        let index: AssetsIndex = serde_json::from_slice(&bytes).map_err(|_| {
            DomainError::new(ErrorKind::IntegrityMismatch, "catalog.bad_assets_index", false)
        })?;
        if index.objects.len() > MAX_ASSETS {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "catalog.too_many_assets",
                false,
            ));
        }
        if !v.asset_index_id.is_empty() {
            // Игра читает индекс с диска по `--assetIndex <id>`.
            let path = dest_dir
                .join("assets/indexes")
                .join(format!("{}.json", v.asset_index_id));
            if let Some(parent) = path.parent() {
                let _ = self.fs.create_private_dir(parent).await;
            }
            self.fs.write_atomic(&path, &bytes, 0o600).await?;
        }
        let mut missing = BTreeMap::new();
        for object in index.objects.values() {
            if object.hash.len() < 2 {
                return Err(DomainError::new(
                    ErrorKind::IntegrityMismatch,
                    "catalog.bad_asset_hash",
                    false,
                ));
            }
            let dest = dest_dir
                .join("assets/objects")
                .join(&object.hash[..2])
                .join(&object.hash);
            if let Ok(Some(meta)) = self.fs.metadata(&dest).await {
                if object.size == 0 || meta.size == object.size {
                    continue;
                }
            }
            // По hash: два имени с одним объектом не должны писать в один файл.
            missing.insert(object.hash.clone(), (dest, object.size));
        }
        // Объектов тысячи: по одному это десятки минут на первом запуске.
        stream::iter(missing)
            .map(|(hash, (dest, size))| async move {
                let url =
                    format!("https://resources.download.minecraft.net/{}/{hash}", &hash[..2]);
                self.download_hashed(url, dest, &hash, size).await
            })
            .buffer_unordered(PARALLEL_ASSETS)
            .try_collect::<()>()
            .await
    }

    pub async fn extract_natives(
        &self,
        v: &VersionJson,
        dest_dir: &Path,
        natives_dir: &Path,
    ) -> Result<()> {
        use std::io::Read as _;
        for lib in &v.libraries {
            let Some(classifier) = native_classifier(lib) else {
                continue;
            };
            let rel = library_rel_path(lib, Some(&classifier));
            let jar = dest_dir.join("libraries").join(&rel);
            let bytes = match self.fs.read(&jar).await {
                Ok(bytes) => bytes,
                Err(err) if err.kind == ErrorKind::NotFound => continue,
                Err(err) => return Err(err),
            };
            let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "catalog.bad_zip", false)
            })?;
            // Валидация всех имён до распаковки любого файла.
            for i in 0..archive.len() {
                let name = archive.by_index(i).map_err(|_| {
                    DomainError::new(ErrorKind::IntegrityMismatch, "catalog.bad_zip", false)
                })?.name().to_string();
                validate_archive_entry(&name).map_err(|_| {
                    DomainError::new(ErrorKind::InvalidInput, "catalog.zip_traversal", false)
                })?;
            }
            for i in 0..archive.len() {
                let mut entry = archive.by_index(i).map_err(|_| {
                    DomainError::new(ErrorKind::IntegrityMismatch, "catalog.bad_zip", false)
                })?;
                if entry.name().ends_with('/') {
                    continue;
                }
                let out_path = natives_dir.join(entry.name());
                if let Some(parent) = out_path.parent() {
                    let _ = self.fs.create_private_dir(parent).await;
                }
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf).map_err(|_| {
                    DomainError::new(ErrorKind::IntegrityMismatch, "catalog.bad_zip", false)
                })?;
                self.fs.write_atomic(&out_path, &buf, 0o644).await?;
            }
        }
        Ok(())
    }
}

