//! Исполнитель синка: применяет `PlanAction` через Downloader/FS,
//! журнал intent→applied→committed в LocalStore, managed-реестр и
//! sha-индекс обновляются по факту.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::downloader::{CancelToken, DownloadPriority, DownloadSpec, Downloader, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::logs::{LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain};
use crate::modpack::actor::GameDirActor;
use crate::modpack::manifest::{validate_manifest_path, ExternalModPolicy, Manifest, ManifestFile};
use crate::modpack::planner::{download_url, PlanAction};
use crate::modpack::sha_index::{
    load_managed, save_managed, ManagedEntry, ManagedMap, ShaIndexEntry, ShaIndexStore,
};
use crate::operations::OperationRegistry;
use crate::paths::{DataPaths, InstanceKey};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::local_store::LocalStore;

pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub downloaded: u64,
    pub renamed_dis: u64,
    pub renamed_enable: u64,
    pub deleted_managed: u64,
    pub skipped_user: u64,
    pub audited_external: Vec<String>,
}

pub struct SyncJournal {
    store: Arc<dyn LocalStore>,
    instance_key: String,
    operation_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JournalRecord {
    pub state: String,
    pub generation: u64,
    pub plan_blake3: String,
    pub operation_id: String,
    pub instance_key: String,
}

const JOURNAL_TABLE: &str = "journal";

impl SyncJournal {
    pub fn new(store: Arc<dyn LocalStore>, instance_key: &InstanceKey, operation_id: &str) -> Self {
        Self {
            store,
            instance_key: instance_key.to_string(),
            operation_id: operation_id.to_string(),
        }
    }

    pub fn operation_id(&self) -> &str {
        &self.operation_id
    }

    fn key(&self) -> String {
        format!("journal:sync:{}:{}", self.instance_key, self.operation_id)
    }

    pub async fn write_state(
        &self,
        state: &str,
        generation: u64,
        plan_blake3: &str,
    ) -> Result<()> {
        let record = JournalRecord {
            state: state.to_string(),
            generation,
            plan_blake3: plan_blake3.to_string(),
            operation_id: self.operation_id.clone(),
            instance_key: self.instance_key.clone(),
        };
        let bytes = serde_json::to_vec(&record).expect("JournalRecord сериализуется");
        self.store.put(JOURNAL_TABLE, &self.key(), &bytes).await
    }

    pub async fn read(&self) -> Result<Option<JournalRecord>> {
        match self.store.get(JOURNAL_TABLE, &self.key()).await? {
            Some(bytes) => Ok(Some(serde_json::from_slice(&bytes).map_err(|_| {
                DomainError::new(ErrorKind::CorruptState, "journal.corrupt", false)
            })?)),
            None => Ok(None),
        }
    }

    pub async fn clear(&self) -> Result<()> {
        self.store.delete(JOURNAL_TABLE, &self.key()).await
    }

    /// Все журналы (для replay): intent/applied/committed из LocalStore.
    pub async fn list_open(store: &Arc<dyn LocalStore>) -> Result<Vec<JournalRecord>> {
        let mut out = Vec::new();
        for key in store.list_keys(JOURNAL_TABLE, "journal:sync:").await? {
            if let Some(bytes) = store.get(JOURNAL_TABLE, &key).await? {
                if let Ok(record) = serde_json::from_slice::<JournalRecord>(&bytes) {
                    out.push(record);
                }
            }
        }
        Ok(out)
    }
}

pub fn parse_instance_key_string(text: &str) -> Option<InstanceKey> {
    let mut parts = text.splitn(3, '/');
    let server_id = parts.next()?.to_string();
    let build_key = parts.next()?.to_string();
    let loader = parts.next()?.to_string();
    if server_id.is_empty() || build_key.is_empty() || loader.is_empty() || loader.contains('/') {
        return None;
    }
    Some(InstanceKey { server_id, build_key, loader })
}

pub struct SyncExecutor {
    downloader: Arc<Downloader>,
    fs: Arc<dyn FileSystem>,
    paths: DataPaths,
    sha_index: Arc<ShaIndexStore>,
    actor: GameDirActor,
    clock: Arc<dyn Clock>,
    logs: Option<Arc<LogHub>>,
    registry: Arc<OperationRegistry>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct BlockedFile {
    blocked: Vec<String>,
}


mod exec_a;
mod exec_b;


#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests2;
