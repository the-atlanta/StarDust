//! GameDirActor: владелец выборов модов/профиля на инстанс и очередь синка
//! (Task 3b). Toggle во время активного синка ставится в очередь и
//! применяется после синка с перепланированием по generation.
//! Манифест кэшируется из `get_choices` — по нему `set_enabled`/
//! `select_profile` проверяют неизвестные id.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;

use crate::downloader::{DownloadPool, Downloader};
use crate::error::{DomainError, ErrorKind, Result};
use crate::logs::LogHub;
use crate::modpack::executor::{parse_instance_key_string, SyncExecutor, SyncJournal};
use crate::modpack::manifest::{ExternalModPolicy, Manifest, ManifestFetcher};
use crate::modpack::planner::{dis_path, is_enabled, plan, IndexView, ModChoices, PlanAction};
use crate::modpack::sha_index::{build_index_view, load_managed, ShaIndexStore};
use crate::operations::OperationRegistry;
use crate::paths::{DataPaths, InstanceKey};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::local_store::LocalStore;
use crate::settings::SettingsActor;

/// Зависимости синка (Task 3b): без них `sync_now` — честная ошибка.
/// Downloader создаётся на каждый синк с allowlist, расширенным
/// `manifest.cdn_hosts` (+ хосты per-file URL).
#[derive(Clone)]
pub struct SyncDeps {
    pub fetcher: Arc<ManifestFetcher>,
    pub backend: Arc<crate::backend::BackendClient>,
    pub sha_index: Arc<ShaIndexStore>,
    pub pool: Arc<DownloadPool>,
    pub clock: Arc<dyn Clock>,
    pub idgen: Arc<dyn crate::ports::idgen::IdGen>,
    pub registry: Arc<OperationRegistry>,
    pub logs: Option<Arc<LogHub>>,
    pub settings: Option<SettingsActor>,
    pub journal_store: Arc<dyn LocalStore>,
}

fn extended_downloader(
    deps: &SyncDeps,
    fs: Arc<dyn FileSystem>,
    manifest: &Manifest,
) -> Arc<Downloader> {
    let mut hosts: Vec<String> = manifest.cdn_hosts.clone();
    for file in &manifest.files {
        if !file.url.is_empty() {
            if let Ok(parsed) = url::Url::parse(&file.url) {
                if let Some(host) = parsed.host_str() {
                    if !hosts.iter().any(|h| h == host) {
                        hosts.push(host.to_string());
                    }
                }
            }
        }
    }
    Arc::new(Downloader::new(
        deps.backend.with_extra_hosts(&hosts),
        fs,
        deps.clock.clone(),
        deps.idgen.clone(),
        deps.pool.clone(),
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SelectedProfileFile {
    profile_id: String,
}

#[derive(Default)]
struct ActorState {
    manifests: HashMap<String, Manifest>,
    sync_active: HashSet<String>,
    queued_toggles: Vec<(InstanceKey, String, bool)>,
    cancels: HashMap<String, Arc<AtomicBool>>,
}

#[derive(Clone)]
pub struct GameDirActor {
    fs: Arc<dyn FileSystem>,
    paths: DataPaths,
    state: Arc<AsyncMutex<ActorState>>,
    sync_deps: Option<SyncDeps>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackFileOnDisk {
    /// "shaderpacks" | "resourcepacks".
    pub kind: String,
    /// Полный путь в инстансе ("shaderpacks/x.zip").
    pub path: String,
    pub size_bytes: u64,
}

/// Фильтр файлов по выбранному профилю: общие файлы (`profiles` пуст) видны
/// всегда, профильные — только в своём профиле.
pub fn filter_manifest_for_profile(manifest: &Manifest, selected: Option<&str>) -> Manifest {
    let mut filtered = manifest.clone();
    if let Some(profile_id) = selected {
        filtered.files.retain(|f| {
            f.profiles.is_empty() || f.profiles.iter().any(|p| p == profile_id)
        });
    }
    filtered
}

fn validate_key(key: &InstanceKey) -> Result<()> {
    InstanceKey::validate_segment(&key.server_id)?;
    InstanceKey::validate_segment(&key.build_key)?;
    InstanceKey::validate_segment(&key.loader)?;
    Ok(())
}


mod act_a;
mod act_b;
mod pack_files;
mod sync;

use self::sync::run_sync;


#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests2;
