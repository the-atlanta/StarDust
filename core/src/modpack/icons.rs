//! Название, описание и значок мода, которого нет на диске (выключен и не
//! скачан): jar один раз качается в фоне в кэш и читается оттуда.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use crate::backend::BackendClient;
use crate::downloader::{DownloadPool, DownloadPriority, DownloadSpec, Downloader};
use crate::modpack::executor::SyncExecutor;
use crate::modpack::jar_meta::{read_meta, JarMeta};
use crate::modpack::manifest::{Manifest, ManifestFile};
use crate::modpack::planner::download_url;
use crate::ports::clock::SystemClock;
use crate::ports::file_system::FileSystem;
use crate::ports::idgen::SystemIdGen;

/// Крупнее — не тянем ради значка.
const MAX_JAR_BYTES: u64 = 16 * 1024 * 1024;

struct Cache {
    backend: Arc<BackendClient>,
    fs: Arc<dyn FileSystem>,
    dir: PathBuf,
    pool: Arc<DownloadPool>,
    asked: Mutex<HashSet<String>>,
}

static CACHE: OnceLock<Cache> = OnceLock::new();

pub fn init(backend: Arc<BackendClient>, fs: Arc<dyn FileSystem>, root: PathBuf) {
    let _ = CACHE.set(Cache {
        backend,
        fs,
        dir: root.join("cache").join("mod-meta"),
        pool: Arc::new(DownloadPool::new(2)),
        asked: Mutex::new(HashSet::new()),
    });
}

/// Метаданные из кэша; если их ещё нет — запускает загрузку и отвечает `None`.
pub fn cached_or_fetch(manifest: &Manifest, file: &ManifestFile) -> Option<JarMeta> {
    let cache = CACHE.get()?;
    let hash = file.sha1.as_ref().or(file.blake3.as_ref())?;
    if hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let path = cache.dir.join(format!("{hash}.jar"));
    if let Ok(bytes) = std::fs::read(&path) {
        return read_meta(&bytes);
    }
    if file.size > MAX_JAR_BYTES || !cache.asked.lock().ok()?.insert(hash.clone()) {
        return None;
    }
    let url = download_url(manifest, file);
    let host = url::Url::parse(&url).ok()?.host_str()?.to_string();
    let spec = DownloadSpec {
        url,
        dest_path: path,
        expected: SyncExecutor::expected_hash(&file.blake3, &file.sha1).ok()?,
        max_bytes: MAX_JAR_BYTES,
    };
    let downloader = Downloader::new(
        cache.backend.with_extra_hosts(&[host]),
        cache.fs.clone(),
        Arc::new(SystemClock),
        Arc::new(SystemIdGen),
        cache.pool.clone(),
    );
    tokio::spawn(async move {
        if let Err(err) = downloader.download(spec, DownloadPriority::Background, &|_| {}).await {
            tracing::warn!(code = %err.code, "значок мода не скачался");
        }
    });
    None
}
