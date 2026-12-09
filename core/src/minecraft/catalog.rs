//! Каталог Mojang: version.json, libraries, assets, natives.
//! Все загрузки — Downloader с ExpectedHash::Sha1 (внешний протокол Mojang,
//! решение владельца №2). Zip-записи natives валидируются от traversal
//! до распаковки (Review Focus п.4).

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha1::{Digest, Sha1};

use crate::backend::{classify_http_status, BackendClient};
use crate::downloader::{DownloadPriority, DownloadSpec, Downloader, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::java::resolver::validate_archive_entry;
use crate::ports::file_system::FileSystem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    pub name: String,
    pub sha1: String,
    pub size: u64,
    pub url: String,
    pub natives: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionJson {
    pub id: String,
    pub main_class: String,
    pub libraries: Vec<LibraryEntry>,
    pub assets_index_url: String,
}

#[derive(Debug, serde::Deserialize)]
struct RawArtifact {
    url: Option<String>,
    sha1: Option<String>,
    size: Option<u64>,
}

#[derive(Debug, serde::Deserialize)]
struct RawDownloads {
    artifact: Option<RawArtifact>,
}

#[derive(Debug, serde::Deserialize)]
struct RawLibrary {
    name: String,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    natives: Option<BTreeMap<String, String>>,
    #[serde(default)]
    downloads: Option<RawDownloads>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum RawAssetIndex {
    Url(String),
    Object { url: Option<String> },
}

#[derive(Debug, serde::Deserialize)]
struct RawVersionJson {
    #[serde(default)]
    id: String,
    #[serde(default, rename = "mainClass")]
    main_class: String,
    #[serde(default)]
    libraries: Vec<RawLibrary>,
    #[serde(default, rename = "assetIndex")]
    asset_index: Option<RawAssetIndex>,
}

pub fn parse_version_json(bytes: &[u8]) -> Result<VersionJson> {
    let raw: RawVersionJson = serde_json::from_slice(bytes).map_err(|_| {
        DomainError::new(ErrorKind::InvalidInput, "catalog.bad_version_json", false)
    })?;
    let libraries = raw
        .libraries
        .into_iter()
        .map(|lib| {
            let artifact = lib.downloads.and_then(|d| d.artifact);
            LibraryEntry {
                name: lib.name,
                sha1: lib
                    .sha1
                    .or_else(|| artifact.as_ref().and_then(|a| a.sha1.clone()))
                    .unwrap_or_default(),
                size: lib
                    .size
                    .or_else(|| artifact.as_ref().and_then(|a| a.size))
                    .unwrap_or(0),
                url: lib
                    .url
                    .or_else(|| artifact.and_then(|a| a.url))
                    .unwrap_or_default(),
                natives: lib.natives,
            }
        })
        .collect();
    let assets_index_url = match raw.asset_index {
        Some(RawAssetIndex::Url(url)) => url,
        Some(RawAssetIndex::Object { url }) => url.unwrap_or_default(),
        None => String::new(),
    };
    Ok(VersionJson {
        id: raw.id,
        main_class: raw.main_class,
        libraries,
        assets_index_url,
    })
}

fn os_token() -> &'static str {
    if cfg!(target_os = "macos") {
        "osx"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn native_classifier(lib: &LibraryEntry) -> Option<String> {
    lib.natives.as_ref().and_then(|map| map.get(os_token()).cloned())
}

fn library_rel_path(lib: &LibraryEntry, classifier: Option<&str>) -> String {
    let mut parts = lib.name.split(':');
    let group = parts.next().unwrap_or("");
    let artifact = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("");
    let classifier_suffix = match classifier {
        Some(c) => format!("-{c}"),
        None => String::new(),
    };
    format!(
        "{}/{artifact}/{version}/{artifact}-{version}{classifier_suffix}.jar",
        group.replace('.', "/")
    )
}

fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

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
            let url = format!(
                "https://resources.download.minecraft.net/{}/{}",
                &object.hash[..2],
                object.hash
            );
            self.download_hashed(url, dest, &object.hash, object.size).await?;
        }
        Ok(())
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


#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::downloader::DownloadPool;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
    use crate::ports::idgen::DeterministicIdGen;
    use std::io::Write as _;
    use std::net::IpAddr;

    fn harness(fake: FakeHttpClient, fs: Arc<FakeFileSystem>) -> MinecraftCatalog {
        let resolver = FakeDnsResolver::new();
        for host in [
            "piston-meta.mojang.com",
            "libraries.minecraft.net",
            "resources.download.minecraft.net",
            "piston-data.mojang.com",
        ] {
            resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
        }
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy {
                allowed_hosts: vec![
                    "piston-meta.mojang.com".to_string(),
                    "libraries.minecraft.net".to_string(),
                    "resources.download.minecraft.net".to_string(),
                    "piston-data.mojang.com".to_string(),
                ],
                allow_private_dev: false,
            },
            Arc::new(resolver),
        ));
        let downloader = Arc::new(Downloader::new(
            backend.clone(),
            fs.clone(),
            Arc::new(ManualClock::new(0)),
            Arc::new(DeterministicIdGen::new(1)),
            Arc::new(DownloadPool::new(2)),
        ));
        MinecraftCatalog::new(backend, downloader, fs)
    }

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(Cursor::new(&mut buf));
            let options = zip::write::SimpleFileOptions::default();
            for (name, content) in entries {
                zip.start_file(*name, options).unwrap();
                zip.write_all(content).unwrap();
            }
            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn parse_mojang_downloads_shape() {
        let v = parse_version_json(
            br#"{"id":"1.21.1","mainClass":"net.minecraft.client.main.Main","assetIndex":{"url":"https://piston-data.mojang.com/index.json"},"libraries":[{"name":"net.fabricmc:yarn:1.21.1","downloads":{"artifact":{"url":"https://libraries.minecraft.net/yarn.jar","sha1":"abc","size":10}}}]}"#,
        )
        .unwrap();
        assert_eq!(v.id, "1.21.1");
        assert_eq!(v.assets_index_url, "https://piston-data.mojang.com/index.json");
        assert_eq!(v.libraries[0].sha1, "abc");
        assert_eq!(v.libraries[0].url, "https://libraries.minecraft.net/yarn.jar");
    }

    #[tokio::test]
    async fn sha1_mismatch_library_fails_without_continuing() {
        let content = b"expected-content";
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar",
            200,
            vec![],
            vec![b"wrong-bytes".to_vec()],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let catalog = harness(fake, fs.clone());
        let v = VersionJson {
            id: "1.21.1".to_string(),
            main_class: "Main".to_string(),
            libraries: vec![LibraryEntry {
                name: "org.example:liba:1.0".to_string(),
                sha1: sha1_hex(content),
                size: content.len() as u64,
                url: "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar".to_string(),
                natives: None,
            }],
            assets_index_url: String::new(),
        };
        let err = catalog
            .ensure_libraries(&v, Path::new("instance"))
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
        assert!(
            fs.file_bytes(Path::new("instance/libraries/org/example/liba/1.0/liba-1.0.jar")).is_none(),
            "битый артефакт не должен лежать в libraries"
        );
    }

    #[tokio::test]
    async fn natives_zip_traversal_rejected_before_extract() {
        let zip_bytes = build_zip(&[("../evil.dll", b"evil"), ("good.dll", b"good")]);
        let fs = Arc::new(FakeFileSystem::new());
        let jar_dest = Path::new("instance/libraries/org/example/libn/1.0/libn-1.0-natives-linux.jar");
        fs.seed_file(jar_dest, zip_bytes);
        let catalog = harness(FakeHttpClient::new(), fs.clone());
        let mut natives = BTreeMap::new();
        natives.insert("linux".to_string(), "natives-linux".to_string());
        if cfg!(target_os = "macos") {
            natives.insert("osx".to_string(), "natives-linux".to_string());
        }
        let v = VersionJson {
            id: "1.21.1".to_string(),
            main_class: "Main".to_string(),
            libraries: vec![LibraryEntry {
                name: "org.example:libn:1.0".to_string(),
                sha1: String::new(),
                size: 0,
                url: String::new(),
                natives: Some(natives),
            }],
            assets_index_url: String::new(),
        };
        let err = catalog
            .extract_natives(&v, Path::new("instance"), Path::new("instance/natives"))
            .await
            .unwrap_err();
        assert_eq!(err.code, "catalog.zip_traversal");
        assert!(
            !fs.keys().iter().any(|k| k.to_string_lossy().contains("evil")),
            "файл за пределами natives не должен создаваться: {:?}",
            fs.keys()
        );
    }

    #[tokio::test]
    async fn ensure_libraries_second_time_downloads_nothing() {
        let content = b"library-bytes";
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar",
            200,
            vec![],
            vec![content.to_vec()],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let catalog = harness(fake.clone(), fs);
        let v = VersionJson {
            id: "1.21.1".to_string(),
            main_class: "Main".to_string(),
            libraries: vec![LibraryEntry {
                name: "org.example:liba:1.0".to_string(),
                sha1: sha1_hex(content),
                size: content.len() as u64,
                url: "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar".to_string(),
                natives: None,
            }],
            assets_index_url: String::new(),
        };
        let cp1 = catalog.ensure_libraries(&v, Path::new("instance")).await.unwrap();
        assert_eq!(cp1.len(), 1);
        let count1 = fake.requests().len();
        let cp2 = catalog.ensure_libraries(&v, Path::new("instance")).await.unwrap();
        assert_eq!(cp2, cp1);
        assert_eq!(fake.requests().len(), count1, "повторное обеспечение не качает");
    }

    #[tokio::test]
    async fn version_json_fetches_manifest_then_caches() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
            200,
            vec![],
            vec![br#"{"versions":[{"id":"1.21.1","url":"https://piston-meta.mojang.com/v/1.21.1.json"}]}"#.to_vec()],
        );
        fake.add_route(
            "GET",
            "https://piston-meta.mojang.com/v/1.21.1.json",
            200,
            vec![],
            vec![br#"{"id":"1.21.1","mainClass":"Main","libraries":[],"assetIndex":{"url":"https://piston-data.mojang.com/assets/1.json"}}"#.to_vec()],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let catalog = harness(fake.clone(), fs);
        let v = catalog.version_json("1.21.1", Path::new("instance")).await.unwrap();
        assert_eq!(v.id, "1.21.1");
        let count = fake.requests().len();
        let v2 = catalog.version_json("1.21.1", Path::new("instance")).await.unwrap();
        assert_eq!(v2, v);
        assert_eq!(fake.requests().len(), count, "второй вызов — из кэша");
    }
}
