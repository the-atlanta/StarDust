//! Индекс SHA файлов инстанса в LocalStore (redb) + managed-реестр
//! `managed-files.json`. Сверка по size+mtime: совпали — хэш из индекса
//! без перечитывания содержимого (И-4: повторный синк не качает неизменённое).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::error::{DomainError, ErrorKind, Result};
use crate::modpack::planner::{IndexFingerprint, IndexView};
use crate::ports::file_system::FileSystem;
use crate::ports::local_store::LocalStore;

const TABLE: &str = "sha";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShaIndexEntry {
    pub path: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub blake3: Option<String>,
    pub sha1: Option<String>,
}

#[derive(Clone)]
pub struct ShaIndexStore {
    store: Arc<dyn LocalStore>,
}

fn entry_key(instance_key: &str, path: &str) -> String {
    format!("sha:{instance_key}:{path}")
}

fn corrupt() -> DomainError {
    DomainError::new(ErrorKind::CorruptState, "sha_index.corrupt", false)
}

impl ShaIndexStore {
    pub fn new(store: Arc<dyn LocalStore>) -> Self {
        Self { store }
    }

    pub async fn lookup(&self, instance_key: &str, path: &str) -> Result<Option<ShaIndexEntry>> {
        match self.store.get(TABLE, &entry_key(instance_key, path)).await? {
            Some(bytes) => Ok(Some(serde_json::from_slice(&bytes).map_err(|_| corrupt())?)),
            None => Ok(None),
        }
    }

    pub async fn record(&self, instance_key: &str, entry: &ShaIndexEntry) -> Result<()> {
        let bytes = serde_json::to_vec(entry).expect("ShaIndexEntry сериализуется");
        self.store
            .put(TABLE, &entry_key(instance_key, &entry.path), &bytes)
            .await
    }

    pub async fn entries(&self, instance_key: &str) -> Result<Vec<ShaIndexEntry>> {
        let prefix = format!("sha:{instance_key}:");
        let keys = self.store.list_keys(TABLE, &prefix).await?;
        let mut out = Vec::new();
        for key in keys {
            // list_keys возвращает остаток после table-sep: полный ключ
            // `sha:{instance_key}:{path}`; path восстанавливаем lookup'ом.
            if let Some(bytes) = self.store.get(TABLE, &key).await? {
                out.push(serde_json::from_slice::<ShaIndexEntry>(&bytes).map_err(|_| corrupt())?);
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    pub async fn remove(&self, instance_key: &str, path: &str) -> Result<()> {
        self.store.delete(TABLE, &entry_key(instance_key, path)).await
    }

    pub async fn remove_instance(&self, instance_key: &str) -> Result<()> {
        let prefix = format!("sha:{instance_key}:");
        for key in self.store.list_keys(TABLE, &prefix).await? {
            self.store.delete(TABLE, &key).await?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub applied_at_ms: i64,
}

pub type ManagedMap = BTreeMap<String, ManagedEntry>;

pub async fn load_managed(fs: &dyn FileSystem, path: &Path) -> Result<ManagedMap> {
    match fs.read(path).await {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
            DomainError::new(ErrorKind::CorruptState, "managed.corrupt", false)
        }),
        Err(err) if err.kind == ErrorKind::NotFound => Ok(ManagedMap::new()),
        Err(err) => Err(err),
    }
}

pub async fn save_managed(fs: &dyn FileSystem, path: &Path, managed: &ManagedMap) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(managed).expect("ManagedMap сериализуется");
    fs.write_atomic(path, &bytes, 0o600).await
}

fn hash_bytes(bytes: &[u8]) -> (String, String) {
    let blake3 = blake3::hash(bytes).to_hex().to_string();
    let digest = Sha1::digest(bytes);
    let sha1: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    (blake3, sha1)
}

/// Строит IndexView по кандидатам путей: size+mtime совпали с индексом —
/// хэш берётся из индекса без чтения файла; иначе файл читается, хэшится
/// и запись индекса обновляется.
pub async fn build_index_view(
    store: &ShaIndexStore,
    fs: &dyn FileSystem,
    base: &Path,
    instance_key: &str,
    candidates: &BTreeSet<String>,
) -> Result<IndexView> {
    let mut view = IndexView::new();
    for path in candidates {
        let full = base.join(path);
        let Some(meta) = fs.metadata(&full).await? else {
            continue;
        };
        if meta.is_dir {
            continue;
        }
        if let Some(entry) = store.lookup(instance_key, path).await? {
            if entry.size == meta.size && entry.mtime_ms == meta.mtime_ms {
                view.insert(
                    path.clone(),
                    IndexFingerprint {
                        size: entry.size,
                        mtime_ms: entry.mtime_ms,
                        blake3: entry.blake3.clone(),
                        sha1: entry.sha1.clone(),
                    },
                );
                continue;
            }
        }
        let bytes = fs.read(&full).await?;
        let (blake3, sha1) = hash_bytes(&bytes);
        store
            .record(
                instance_key,
                &ShaIndexEntry {
                    path: path.clone(),
                    size: meta.size,
                    mtime_ms: meta.mtime_ms,
                    blake3: Some(blake3.clone()),
                    sha1: Some(sha1.clone()),
                },
            )
            .await?;
        view.insert(
            path.clone(),
            IndexFingerprint {
                size: meta.size,
                mtime_ms: meta.mtime_ms,
                blake3: Some(blake3),
                sha1: Some(sha1),
            },
        );
    }
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::{FakeFileSystem, InMemoryLocalStore};
    use crate::ports::local_store::RedbLocalStore;
    use std::path::PathBuf;

    #[tokio::test]
    async fn record_lookup_persists_across_store_instances_on_same_redb_file() {
        let dir = std::env::temp_dir().join(format!("stardust-shaidx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("queues.redb");
        let entry = ShaIndexEntry {
            path: "mods/a.jar".to_string(),
            size: 42,
            mtime_ms: 777,
            blake3: Some("b3".to_string()),
            sha1: Some("s1".to_string()),
        };
        {
            let store = ShaIndexStore::new(Arc::new(RedbLocalStore::new(&db_path).unwrap()));
            store.record("s1/b1/fabric", &entry).await.unwrap();
        }
        let reopened = ShaIndexStore::new(Arc::new(RedbLocalStore::new(&db_path).unwrap()));
        assert_eq!(
            reopened.lookup("s1/b1/fabric", "mods/a.jar").await.unwrap(),
            Some(entry.clone())
        );
        let entries = reopened.entries("s1/b1/fabric").await.unwrap();
        assert_eq!(entries, vec![entry]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn size_and_mtime_hit_avoids_rereading_file_content() {
        let fs = FakeFileSystem::new();
        let base = PathBuf::from("data/instances/s1/b1/fabric");
        let full = base.join("mods/a.jar");
        fs.seed_file(&full, b"hello world");
        let meta = fs.metadata(&full).await.unwrap().unwrap();
        let index = ShaIndexStore::new(Arc::new(InMemoryLocalStore::new()));
        index
            .record(
                "s1/b1/fabric",
                &ShaIndexEntry {
                    path: "mods/a.jar".to_string(),
                    size: meta.size,
                    mtime_ms: meta.mtime_ms,
                    blake3: Some("intentionally-wrong-but-indexed".to_string()),
                    sha1: None,
                },
            )
            .await
            .unwrap();

        let events_before = fs.events().len();
        let candidates: BTreeSet<String> = ["mods/a.jar".to_string()].into_iter().collect();
        let view = build_index_view(&index, &fs, &base, "s1/b1/fabric", &candidates)
            .await
            .unwrap();
        assert_eq!(
            view.get("mods/a.jar").unwrap().blake3.as_deref(),
            Some("intentionally-wrong-but-indexed"),
            "size+mtime совпали — хэш обязан браться из индекса"
        );
        let new_events = &fs.events()[events_before..];
        assert!(
            !new_events.iter().any(|e| e.starts_with(&format!("read:{}", full.display()))),
            "содержимое файла не должно перечитываться: {new_events:?}"
        );
    }

    #[tokio::test]
    async fn size_mismatch_rehashes_content() {
        let fs = FakeFileSystem::new();
        let base = PathBuf::from("data/instances/s1/b1/fabric");
        let full = base.join("mods/a.jar");
        fs.seed_file(&full, b"hello world");
        let index = ShaIndexStore::new(Arc::new(InMemoryLocalStore::new()));
        index
            .record(
                "s1/b1/fabric",
                &ShaIndexEntry {
                    path: "mods/a.jar".to_string(),
                    size: 999,
                    mtime_ms: 1,
                    blake3: Some("stale".to_string()),
                    sha1: None,
                },
            )
            .await
            .unwrap();
        let candidates: BTreeSet<String> = ["mods/a.jar".to_string()].into_iter().collect();
        let view = build_index_view(&index, &fs, &base, "s1/b1/fabric", &candidates)
            .await
            .unwrap();
        let expected = blake3::hash(b"hello world").to_hex().to_string();
        assert_eq!(view.get("mods/a.jar").unwrap().blake3.as_deref(), Some(expected.as_str()));
    }
}
