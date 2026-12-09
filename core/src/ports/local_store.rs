//! Порт локального стора: `redb` (решение владельца №14) — очереди
//! pending-*, журнал операций, индекс SHA, счётчики. Один писатель — ядро.

use std::path::Path;

use async_trait::async_trait;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

use crate::error::{DomainError, ErrorKind, Result};

const TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("kv");
const SEP: char = '\u{1f}';

#[async_trait]
pub trait LocalStore: Send + Sync {
    async fn get(&self, table: &str, key: &str) -> Result<Option<Vec<u8>>>;
    async fn put(&self, table: &str, key: &str, value: &[u8]) -> Result<()>;
    async fn delete(&self, table: &str, key: &str) -> Result<()>;
    async fn list_keys(&self, table: &str, prefix: &str) -> Result<Vec<String>>;
    async fn incr(&self, table: &str, key: &str) -> Result<u64>;
}

fn storage_key(table: &str, key: &str) -> String {
    format!("{table}{SEP}{key}")
}

fn store_error<E: std::fmt::Display>(err: E) -> DomainError {
    tracing::error!(error = %err, "LocalStore (redb) error");
    DomainError::new(ErrorKind::CorruptState, "local_store.error", false)
}

#[derive(Clone)]
pub struct RedbLocalStore {
    db: std::sync::Arc<Database>,
}

impl RedbLocalStore {
    pub fn new(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| DomainError::from_io(&e))?;
            }
        }
        let db = Database::create(path).map_err(store_error)?;
        Ok(Self {
            db: std::sync::Arc::new(db),
        })
    }

    /// Второй хендл на тот же `Database` (тесты конкурентного incr).
    pub fn with_database(db: Database) -> Self {
        Self {
            db: std::sync::Arc::new(db),
        }
    }
}

#[async_trait]
impl LocalStore for RedbLocalStore {
    async fn get(&self, table: &str, key: &str) -> Result<Option<Vec<u8>>> {
        let txn = self.db.begin_read().map_err(store_error)?;
        let table_def = match txn.open_table(TABLE) {
            Ok(t) => t,
            Err(_) => return Ok(None),
        };
        let sk = storage_key(table, key);
        let result = match table_def.get(sk.as_str()).map_err(store_error)? {
            Some(value) => Ok(Some(value.value().to_vec())),
            None => Ok(None),
        };
        result
    }

    async fn put(&self, table: &str, key: &str, value: &[u8]) -> Result<()> {
        let txn = self.db.begin_write().map_err(store_error)?;
        {
            let mut t = txn.open_table(TABLE).map_err(store_error)?;
            let sk = storage_key(table, key);
            t.insert(sk.as_str(), value).map_err(store_error)?;
        }
        txn.commit().map_err(store_error)
    }

    async fn delete(&self, table: &str, key: &str) -> Result<()> {
        let txn = self.db.begin_write().map_err(store_error)?;
        {
            let mut t = txn.open_table(TABLE).map_err(store_error)?;
            let sk = storage_key(table, key);
            t.remove(sk.as_str()).map_err(store_error)?;
        }
        txn.commit().map_err(store_error)
    }

    async fn list_keys(&self, table: &str, prefix: &str) -> Result<Vec<String>> {
        let txn = self.db.begin_read().map_err(store_error)?;
        let t = match txn.open_table(TABLE) {
            Ok(t) => t,
            Err(_) => return Ok(Vec::new()),
        };
        let table_prefix = format!("{table}{SEP}");
        let mut out = Vec::new();
        let iter = t.iter().map_err(store_error)?;
        for item in iter {
            let (k, _v) = item.map_err(store_error)?;
            let key_str: &str = k.value();
            if let Some(rest) = key_str.strip_prefix(&table_prefix) {
                if rest.starts_with(prefix) {
                    out.push(rest.to_string());
                }
            }
        }
        out.sort();
        Ok(out)
    }

    async fn incr(&self, table: &str, key: &str) -> Result<u64> {
        let txn = self.db.begin_write().map_err(store_error)?;
        let next = {
            let mut t = txn.open_table(TABLE).map_err(store_error)?;
            let sk = storage_key(table, key);
            let current = match t.get(sk.as_str()).map_err(store_error)? {
                Some(value) => {
                    let raw = value.value();
                    if raw.len() == 8 {
                        u64::from_be_bytes(raw.try_into().expect("len == 8"))
                    } else {
                        0
                    }
                }
                None => 0,
            };
            let next = current + 1;
            let bytes = next.to_be_bytes();
            t.insert(sk.as_str(), bytes.as_slice())
                .map_err(store_error)?;
            next
        };
        txn.commit().map_err(store_error)?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stardust-redb-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("queues.redb")
    }

    #[tokio::test]
    async fn put_get_delete_list_and_incr() {
        let path = temp_db_path("basic");
        let store = RedbLocalStore::new(&path).unwrap();

        assert_eq!(store.get("pending", "a").await.unwrap(), None);
        store.put("pending", "a", b"one").await.unwrap();
        store.put("pending", "ab", b"two").await.unwrap();
        store.put("other", "a", b"other").await.unwrap();
        assert_eq!(
            store.get("pending", "a").await.unwrap(),
            Some(b"one".to_vec())
        );
        assert_eq!(
            store.list_keys("pending", "a").await.unwrap(),
            vec!["a".to_string(), "ab".to_string()]
        );

        assert_eq!(store.incr("counters", "seq").await.unwrap(), 1);
        assert_eq!(store.incr("counters", "seq").await.unwrap(), 2);

        store.delete("pending", "a").await.unwrap();
        assert_eq!(store.get("pending", "a").await.unwrap(), None);

        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn concurrent_incr_from_two_handles_is_unique_and_increasing() {
        let path = temp_db_path("concurrent");
        let store = RedbLocalStore::new(&path).unwrap();
        // redb держит файл-лок: два Database на один файл в одном процессе
        // не откроются, поэтому второй инстанс — клон-хендл на тот же Database.
        let mut tasks = Vec::new();
        for _ in 0..20 {
            let handle = store.clone();
            tasks.push(tokio::spawn(async move {
                handle.incr("counters", "seq").await.unwrap()
            }));
        }
        let mut values = Vec::new();
        for task in tasks {
            values.push(task.await.unwrap());
        }
        values.sort_unstable();
        assert_eq!(values, (1..=20).collect::<Vec<u64>>());

        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn reopening_same_file_persists_values() {
        let path = temp_db_path("persist");
        {
            let store = RedbLocalStore::new(&path).unwrap();
            store.put("pending", "k", b"v").await.unwrap();
        }
        let store = RedbLocalStore::new(&path).unwrap();
        assert_eq!(
            store.get("pending", "k").await.unwrap(),
            Some(b"v".to_vec())
        );
        let _ = std::fs::remove_file(&path);
    }
}
