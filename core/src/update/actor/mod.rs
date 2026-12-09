//! UpdateActor: подписанный канал, приватный staging, smoke, install,
//! rollback. Legacy-режим: ручек апдейта у Admin API нет (проверено по
//! old_source) — честный `UnsupportedLoader` без сети; New — целевой путь.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tokio::sync::Mutex as AsyncMutex;

use crate::backend::BackendClient;
use crate::downloader::{DownloadPool, DownloadPriority, DownloadSpec, Downloader, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::java::resolver::{extract_tar_gz_bytes, extract_zip_bytes, remove_recursive};
use crate::logs::LogHub;
use crate::operations::OperationRegistry;
use crate::paths::DataPaths;
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::http::HttpRequest;
use crate::ports::idgen::IdGen;
use crate::ports::local_store::LocalStore;
use crate::ports::process::{ProcessRunner, SpawnSpec};
use crate::settings::SettingsActor;
use crate::update::channel::{
    canary_eligible, compare_versions, verify_signature, UpdateChannel, UpdateManifestDto,
    UPDATE_PUBLIC_KEY_HEX,
};
use crate::update::staging::SecureStagingDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    Downloading,
    Verifying,
    StagingInstall,
    Installing,
    Restarting,
    RolledBack,
    Failed,
}

impl UpdateState {
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            UpdateState::Checking
                | UpdateState::Downloading
                | UpdateState::Verifying
                | UpdateState::StagingInstall
                | UpdateState::Installing
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub channel: UpdateChannel,
    pub sha256: String,
    pub size: u64,
    pub mandatory: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateMode {
    Legacy,
    New,
}

pub struct UpdateDeps {
    pub backend: Arc<BackendClient>,
    pub fs: Arc<dyn FileSystem>,
    pub paths: DataPaths,
    pub runner: Arc<dyn ProcessRunner>,
    pub registry: Arc<OperationRegistry>,
    pub clock: Arc<dyn Clock>,
    pub idgen: Arc<dyn IdGen>,
    pub pool: Arc<DownloadPool>,
    pub store: Arc<dyn LocalStore>,
    pub settings: SettingsActor,
    pub binary_path: PathBuf,
    pub current_version: String,
    pub base_url: String,
    pub mode: UpdateMode,
    pub logs: Option<Arc<LogHub>>,
}

struct UpdateInner {
    state: UpdateState,
    active_op: Option<String>,
    pending_dto: Option<UpdateManifestDto>,
    restart_requested: bool,
    #[cfg(test)]
    fail_before_install: bool,
}

#[derive(Clone)]
pub struct UpdateActor {
    deps: Arc<UpdateDeps>,
    inner: Arc<AsyncMutex<UpdateInner>>,
}

const MAX_UPDATE_BYTES: u64 = 1024 * 1024 * 1024;


mod upd_a;
mod upd_b;


#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests2;
