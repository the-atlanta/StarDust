//! Порт секрет-стора (И-1). Degraded-режим (решение владельца №6):
//! файл 0600 — разрешён, но честно маркируется
//! `SecretStoreStrength::DegradedFile`, никогда не притворяется keychain.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::file_system::FileSystem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretStoreStrength {
    Strong,
    DegradedFile,
    Unavailable,
}

#[async_trait]
pub trait SecretStore: Send + Sync {
    fn strength(&self) -> SecretStoreStrength;
    async fn get(&self, key: &str) -> Result<Option<String>>;
    async fn set(&self, key: &str, value: &str) -> Result<()>;
    async fn delete(&self, key: &str) -> Result<()>;
}

pub struct DegradedFileSecretStore {
    fs: Arc<dyn FileSystem>,
    path: PathBuf,
    lock: tokio::sync::Mutex<()>,
}

impl DegradedFileSecretStore {
    pub fn new(fs: Arc<dyn FileSystem>, path: PathBuf) -> Self {
        Self {
            fs,
            path,
            lock: tokio::sync::Mutex::new(()),
        }
    }

    async fn load_map(&self) -> Result<HashMap<String, String>> {
        match self.fs.read(&self.path).await {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
                DomainError::new(ErrorKind::CorruptState, "secrets.corrupt", false)
            }),
            Err(err) if err.kind == ErrorKind::NotFound => Ok(HashMap::new()),
            Err(err) => Err(err),
        }
    }

    async fn save_map(&self, map: &HashMap<String, String>) -> Result<()> {
        let bytes = serde_json::to_vec(map)
            .map_err(|_| DomainError::new(ErrorKind::Unspecified, "secrets.serialize", false))?;
        self.fs.write_atomic(&self.path, &bytes, 0o600).await
    }
}

#[async_trait]
impl SecretStore for DegradedFileSecretStore {
    fn strength(&self) -> SecretStoreStrength {
        SecretStoreStrength::DegradedFile
    }

    async fn get(&self, key: &str) -> Result<Option<String>> {
        let _guard = self.lock.lock().await;
        Ok(self.load_map().await?.get(key).cloned())
    }

    async fn set(&self, key: &str, value: &str) -> Result<()> {
        let _guard = self.lock.lock().await;
        let mut map = self.load_map().await?;
        map.insert(key.to_string(), value.to_string());
        self.save_map(&map).await
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let _guard = self.lock.lock().await;
        let mut map = self.load_map().await?;
        map.remove(key);
        self.save_map(&map).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::FakeFileSystem;
    use crate::ports::file_system::RealFileSystem;

    #[tokio::test]
    async fn degraded_store_roundtrip_and_strength_is_honest() {
        let fs = Arc::new(FakeFileSystem::new());
        let path = PathBuf::from("session/secrets.json");
        let fs_dyn: Arc<dyn FileSystem> = fs.clone();
        let store = DegradedFileSecretStore::new(fs_dyn, path.clone());

        assert_eq!(store.strength(), SecretStoreStrength::DegradedFile);
        assert_eq!(store.get("k").await.unwrap(), None);
        store.set("k", "v").await.unwrap();
        assert_eq!(store.get("k").await.unwrap(), Some("v".to_string()));
        assert_eq!(fs.file_mode(&path), Some(0o600));

        let store2 = DegradedFileSecretStore::new(fs.clone(), path.clone());
        assert_eq!(store2.get("k").await.unwrap(), Some("v".to_string()));

        store2.delete("k").await.unwrap();
        assert_eq!(store.get("k").await.unwrap(), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn degraded_store_file_mode_is_0600_on_real_fs() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "stardust-secrets-mode-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("secrets.json");
        let fs_dyn: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
        let store = DegradedFileSecretStore::new(fs_dyn, path.clone());
        store.set("token", "secret").await.unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
