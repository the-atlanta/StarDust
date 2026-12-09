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

impl GameDirActor {
    pub fn spawn(fs: Arc<dyn FileSystem>, paths: DataPaths) -> Self {
        Self {
            fs,
            paths,
            state: Arc::new(AsyncMutex::new(ActorState::default())),
            sync_deps: None,
        }
    }

    pub fn spawn_with_sync(fs: Arc<dyn FileSystem>, paths: DataPaths, deps: SyncDeps) -> Self {
        Self {
            fs,
            paths,
            state: Arc::new(AsyncMutex::new(ActorState::default())),
            sync_deps: Some(deps),
        }
    }

    async fn load_persisted(&self, key: &InstanceKey) -> Result<Option<ModChoices>> {
        match self.fs.read(&self.paths.mod_choices(key)).await {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|_| {
                DomainError::new(ErrorKind::CorruptState, "modpack.choices_corrupt", false)
            }),
            Err(err) if err.kind == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    fn merge_defaults(persisted: Option<ModChoices>, manifest: Option<&Manifest>) -> ModChoices {
        let mut choices = persisted.unwrap_or_default();
        if let Some(manifest) = manifest {
            choices.enabled.retain(|mod_id, _| {
                manifest.files.iter().any(|f| &f.mod_id == mod_id)
            });
            for file in &manifest.files {
                choices.enabled.entry(file.mod_id.clone()).or_insert_with(|| {
                    file.platform_enabled_by_default.unwrap_or(file.enabled_by_default)
                });
            }
        }
        choices
    }

    async fn persist_choices(&self, key: &InstanceKey, choices: &ModChoices) -> Result<()> {
        let bytes = serde_json::to_vec(choices).expect("ModChoices сериализуется");
        self.fs
            .write_atomic(&self.paths.mod_choices(key), &bytes, 0o600)
            .await
    }

    pub async fn get_choices(&self, key: &InstanceKey, manifest: &Manifest) -> Result<ModChoices> {
        validate_key(key)?;
        {
            let mut state = self.state.lock().await;
            state
                .manifests
                .insert(key.to_string(), manifest.clone());
        }
        let persisted = self.load_persisted(key).await?;
        Ok(Self::merge_defaults(persisted, Some(manifest)))
    }

    pub async fn set_enabled(
        &self,
        key: &InstanceKey,
        mod_id: String,
        enabled: bool,
    ) -> Result<ModChoices> {
        self.set_enabled_inner(key, mod_id, enabled, false).await
    }

    async fn set_enabled_inner(
        &self,
        key: &InstanceKey,
        mod_id: String,
        enabled: bool,
        force: bool,
    ) -> Result<ModChoices> {
        validate_key(key)?;
        let mut guard = self.state.lock().await;
        let cached_manifest = guard.manifests.get(&key.to_string()).cloned();
        let persisted = self.load_persisted(key).await?;
        let known = match &cached_manifest {
            Some(manifest) => manifest.files.iter().any(|f| f.mod_id == mod_id),
            None => persisted
                .as_ref()
                .map(|c| c.enabled.contains_key(&mod_id))
                .unwrap_or(false),
        };
        if !known {
            return Err(DomainError::new(ErrorKind::NotFound, "modpack.unknown_mod", false));
        }
        let mut choices = Self::merge_defaults(persisted, cached_manifest.as_ref());
        if !force && guard.sync_active.contains(&key.to_string()) {
            // Синк активен: toggle в очередь, применится после синка
            // с перепланированием (generation вырастет при применении).
            guard
                .queued_toggles
                .push((key.clone(), mod_id, enabled));
            return Ok(choices);
        }
        choices.enabled.insert(mod_id, enabled);
        choices.generation += 1;
        self.persist_choices(key, &choices).await?;
        Ok(choices)
    }

    pub async fn choices_generation(&self, key: &InstanceKey) -> Result<u64> {
        validate_key(key)?;
        Ok(self.load_persisted(key).await?.map(|c| c.generation).unwrap_or(0))
    }

    pub async fn is_sync_active(&self, key: &InstanceKey) -> bool {
        self.state
            .lock()
            .await
            .sync_active
            .contains(&key.to_string())
    }

    pub(crate) async fn cancel_flag(&self, op_id: &str) -> Option<Arc<AtomicBool>> {
        self.state
            .lock()
            .await
            .cancels
            .get(op_id)
            .cloned()
    }

    pub async fn cancel_sync(&self, operation_id: &str) -> Result<()> {
        let flag = self.cancel_flag(operation_id).await;
        match flag {
            Some(flag) => {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
            None => {
                let known = match &self.sync_deps {
                    Some(deps) => deps.registry.snapshot(operation_id).is_some(),
                    None => false,
                };
                if known {
                    Ok(())
                } else {
                    Err(DomainError::new(
                        ErrorKind::NotFound,
                        "modpack.operation_not_found",
                        false,
                    ))
                }
            }
        }
    }

    async fn drain_queued(&self, key: &InstanceKey) -> usize {
        let queued: Vec<(InstanceKey, String, bool)> = {
            let mut guard = self.state.lock().await;
            let mut mine = Vec::new();
            let mut rest = Vec::new();
            for item in guard.queued_toggles.drain(..) {
                if item.0 == *key {
                    mine.push(item)
                } else {
                    rest.push(item)
                }
            }
            guard.queued_toggles = rest;
            mine
        };
        let mut applied = 0;
        for (queued_key, mod_id, enabled) in queued {
            match self.set_enabled_inner(&queued_key, mod_id, enabled, true).await {
                Ok(_) => applied += 1,
                Err(err) => {
                    tracing::warn!(code = %err.code, "queued toggle не применён после синка");
                }
            }
        }
        applied
    }

    pub async fn select_profile(&self, key: &InstanceKey, profile_id: String) -> Result<()> {
        validate_key(key)?;
        let guard = self.state.lock().await;
        let known = guard
            .manifests
            .get(&key.to_string())
            .map(|manifest| {
                manifest
                    .profiles
                    .iter()
                    .any(|p| p.profile_id == profile_id)
            })
            .unwrap_or(false);
        if !known {
            return Err(DomainError::new(
                ErrorKind::NotFound,
                "modpack.unknown_profile",
                false,
            ));
        }
        drop(guard);
        let file = SelectedProfileFile { profile_id };
        let bytes = serde_json::to_vec(&file).expect("SelectedProfileFile сериализуется");
        self.fs
            .write_atomic(&self.paths.selected_profile(key), &bytes, 0o600)
            .await
    }

    pub async fn selected_profile(&self, key: &InstanceKey) -> Result<Option<String>> {
        validate_key(key)?;
        match self.fs.read(&self.paths.selected_profile(key)).await {
            Ok(bytes) => {
                let parsed: SelectedProfileFile = serde_json::from_slice(&bytes).map_err(|_| {
                    DomainError::new(ErrorKind::CorruptState, "modpack.profile_corrupt", false)
                })?;
                Ok(Some(parsed.profile_id))
            }
            Err(err) if err.kind == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub async fn is_present(&self, key: &InstanceKey, path: &str) -> Result<bool> {
        let base = self.paths.instance_dir(key);
        let enabled_form = base.join(path);
        let dis_form = base.join(dis_path(path));
        Ok(self.fs.exists(&enabled_form).await || self.fs.exists(&dis_form).await)
    }

    async fn cleanup_sync(&self, key: &InstanceKey, op_id: &str) {
        let mut guard = self.state.lock().await;
        guard.sync_active.remove(&key.to_string());
        guard.cancels.remove(op_id);
    }

    /// Сканирует инстанс: индекс (build_index_view), present-множество и
    /// внешние файлы в `mods/` (не из манифеста/индекса/managed).
    async fn scan_instance(
        &self,
        deps: &SyncDeps,
        key: &InstanceKey,
        manifest: &Manifest,
    ) -> Result<(IndexView, BTreeSet<String>, Vec<String>)> {
        let base = self.paths.instance_dir(key);
        let ik = key.to_string();
        let mut candidates: BTreeSet<String> = BTreeSet::new();
        for file in &manifest.files {
            candidates.insert(file.path.clone());
            candidates.insert(dis_path(&file.path));
        }
        for entry in deps.sha_index.entries(&ik).await? {
            candidates.insert(entry.path.clone());
        }
        let managed = load_managed(&*self.fs, &self.paths.managed_files(key)).await?;
        for path in managed.keys() {
            candidates.insert(path.clone());
        }
        let index = build_index_view(&deps.sha_index, &*self.fs, &base, &ik, &candidates).await?;
        let mut present = BTreeSet::new();
        for candidate in &candidates {
            if self.fs.exists(&base.join(candidate)).await {
                present.insert(candidate.clone());
            }
        }
        let mut externals = Vec::new();
        if let Ok(names) = self.fs.read_dir(&base.join("mods")).await {
            for name in names {
                let rel = format!("mods/{name}");
                let full = base.join(&rel);
                match self.fs.metadata(&full).await {
                    Ok(Some(meta)) if !meta.is_dir => {}
                    _ => continue,
                }
                if manifest.files.iter().any(|f| f.path == rel)
                    || index.contains_key(&rel)
                    || managed.contains_key(&rel)
                {
                    continue;
                }
                externals.push(rel);
            }
        }
        externals.sort();
        Ok((index, present, externals))
    }

    async fn plan_actions_for(
        &self,
        deps: &SyncDeps,
        key: &InstanceKey,
        manifest: &Manifest,
    ) -> Result<(Manifest, Vec<PlanAction>, ModChoices, BTreeSet<String>)> {
        let selected = self.selected_profile(key).await?;
        let filtered = filter_manifest_for_profile(manifest, selected.as_deref());
        let choices = self.get_choices(key, manifest).await?;
        let (index, present, externals) = self.scan_instance(deps, key, &filtered).await?;
        let mut actions = plan(&filtered, &choices, &index, &present, true)?;
        actions.extend(crate::modpack::planner::resolve_conflicts(&filtered, &choices));
        for external in externals {
            actions.push(PlanAction::AuditExternal {
                path: external,
                policy: manifest.external_mod_policy,
            });
        }
        Ok((filtered, actions, choices, present))
    }

    pub async fn sync_now(&self, key: InstanceKey, channel: String) -> Result<String> {
        validate_key(&key)?;
        let deps = self.sync_deps.clone().ok_or_else(|| {
            DomainError::new(ErrorKind::Unspecified, "modpack.sync_unconfigured", false)
        })?;
        let op_id = deps.registry.register("sync");
        {
            let mut guard = self.state.lock().await;
            if guard.sync_active.contains(&key.to_string()) {
                return Err(DomainError::new(ErrorKind::Busy, "sync.already_running", true));
            }
            guard.sync_active.insert(key.to_string());
            guard
                .cancels
                .insert(op_id.clone(), Arc::new(AtomicBool::new(false)));
        }
        let actor = self.clone();
        let op_for_task = op_id.clone();
        tokio::spawn(async move {
            run_sync(actor, deps, op_for_task, key, channel).await;
        });
        Ok(op_id)
    }

    async fn sweep_temps(&self, key: &InstanceKey, manifest: Option<&Manifest>) {
        let base = self.paths.instance_dir(key);
        let mut dirs: BTreeSet<std::path::PathBuf> = BTreeSet::new();
        dirs.insert(base.clone());
        dirs.insert(base.join("mods"));
        if let Some(manifest) = manifest {
            for file in &manifest.files {
                if let Some(parent) = std::path::Path::new(&file.path).parent() {
                    if !parent.as_os_str().is_empty() {
                        dirs.insert(base.join(parent));
                    }
                }
            }
        }
        for dir in dirs {
            if let Ok(names) = self.fs.read_dir(&dir).await {
                for name in names {
                    if name.contains(".download-") {
                        let _ = self.fs.remove(&dir.join(name)).await;
                    }
                }
            }
        }
    }

    /// Replay незакоммиченных журналов: перепланирование от фактического
    /// диска, sweep старых `*.download-*`, без дублей закачек применённого.
    pub async fn replay_on_start(&self) -> Result<()> {
        let deps = match &self.sync_deps {
            Some(deps) => deps.clone(),
            None => return Ok(()),
        };
        let journals = SyncJournal::list_open(&deps.journal_store).await?;
        let mut first_err: Option<DomainError> = None;
        for record in journals {
            let Some(key) = parse_instance_key_string(&record.instance_key) else {
                continue;
            };
            let journal =
                SyncJournal::new(deps.journal_store.clone(), &key, &record.operation_id);
            if record.state == "committed" {
                let _ = journal.clear().await;
                continue;
            }
            let cached = deps.fetcher.state(&key).await.ok().flatten();
            let Some(info) = cached else {
                tracing::warn!(
                    instance = %record.instance_key,
                    "replay: нет кэша манифеста, журнал оставлен"
                );
                continue;
            };
            self.sweep_temps(&key, Some(&info.manifest)).await;
            let executor = SyncExecutor::new(
                extended_downloader(&deps, self.fs.clone(), &info.manifest),
                self.fs.clone(),
                self.paths.clone(),
                deps.sha_index.clone(),
                self.clone(),
                deps.clock.clone(),
                deps.logs.clone(),
                deps.registry.clone(),
            );
            let step = async {
                let (filtered, actions, _choices, _present) =
                    self.plan_actions_for(&deps, &key, &info.manifest).await?;
                executor.apply(&key, &filtered, &actions, &journal).await
            }
            .await;
            if let Err(err) = step {
                tracing::warn!(code = %err.code, instance = %record.instance_key, "replay: apply не удался");
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
        match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

async fn run_sync(actor: GameDirActor, deps: SyncDeps, op_id: String, key: InstanceKey, channel: String) {
    let registry = deps.registry.clone();
    let finish_failed = |actor: &GameDirActor, err: DomainError, phase: &'static str| {
        let actor = actor.clone();
        let registry = registry.clone();
        let op_id = op_id.clone();
        let key = key.clone();
        async move {
            registry.set_phase(&op_id, phase, 0.0);
            registry.finish(&op_id, "failed", Some(err.with_operation(op_id.clone())));
            actor.cleanup_sync(&key, &op_id).await;
        }
    };

    let preload = match &deps.settings {
        Some(settings) => match settings.get().await {
            Ok(snapshot) => {
                deps.pool.resize(snapshot.download_concurrency.max(1) as usize);
                snapshot.preload_disabled_mods
            }
            Err(_) => false,
        },
        // Без настроек лимит пула не трогаем (конструктор вызывающего решает).
        None => false,
    };

    registry.set_phase(&op_id, "sync.fetching_manifest", 0.1);
    let info = match deps.fetcher.fetch(&key, &channel).await {
        Ok(info) => info,
        Err(err) => {
            finish_failed(&actor, err, "sync.failed").await;
            return;
        }
    };
    let manifest = info.manifest;
    let executor = SyncExecutor::new(
        extended_downloader(&deps, actor.fs.clone(), &manifest),
        actor.fs.clone(),
        actor.paths.clone(),
        deps.sha_index.clone(),
        actor.clone(),
        deps.clock.clone(),
        deps.logs.clone(),
        deps.registry.clone(),
    );
    let journal = SyncJournal::new(deps.journal_store.clone(), &key, &op_id);

    let mut replans = 0usize;
    loop {
        replans += 1;
        if replans > 10 {
            finish_failed(
                &actor,
                DomainError::new(ErrorKind::Conflict, "sync.replan_loop", false),
                "sync.failed",
            )
            .await;
            return;
        }
        registry.set_phase(&op_id, "sync.planning", 0.2);
        let (filtered, actions, choices, present) =
            match actor.plan_actions_for(&deps, &key, &manifest).await {
                Ok(planned) => planned,
                Err(err) => {
                    finish_failed(&actor, err, "sync.failed").await;
                    return;
                }
            };
        match executor.apply(&key, &filtered, &actions, &journal).await {
            Ok(_report) => {
                let drained = actor.drain_queued(&key).await;
                if drained > 0 {
                    continue;
                }
                if preload {
                    registry.set_phase(&op_id, "sync.downloading", 0.9);
                    for file in &filtered.files {
                        if file.optional
                            && !is_enabled(file, &choices)
                            && !present.contains(&file.path)
                            && !present.contains(&dis_path(&file.path))
                        {
                            if let Err(err) =
                                executor.preload_one(&key, &filtered, file, &dis_path(&file.path)).await
                            {
                                tracing::warn!(code = %err.code, mod_id = %file.mod_id, "preload отключённого мода не удался");
                            }
                        }
                    }
                }
                registry.set_phase(&op_id, "sync.done", 1.0);
                registry.finish(&op_id, "succeeded", None);
                actor.cleanup_sync(&key, &op_id).await;
                return;
            }
            Err(err) if err.code == "sync.generation_changed" => {
                let _ = actor.drain_queued(&key).await;
                continue;
            }
            Err(err) if err.kind == ErrorKind::Cancelled => {
                registry.set_phase(&op_id, "sync.cancelled", 0.0);
                registry.finish(
                    &op_id,
                    "cancelled",
                    Some(err.with_operation(op_id.clone())),
                );
                actor.cleanup_sync(&key, &op_id).await;
                return;
            }
            Err(err) => {
                finish_failed(&actor, err, "sync.failed").await;
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modpack::manifest::{
        FileSide, LoaderKindDomain, ManifestDependency, ManifestFile, ManifestProfile,
    };
    use crate::ports::fake::{FakeFileSystem, FakeHttpClient};
    use std::path::PathBuf;

    fn test_file(mod_id: &str, enabled_by_default: bool, platform: Option<bool>) -> ManifestFile {
        ManifestFile {
            mod_id: mod_id.to_string(),
            path: format!("mods/{mod_id}.jar"),
            url: String::new(),
            size: 1,
            blake3: Some("h".to_string()),
            sha1: None,
            side: FileSide::Both,
            optional: true,
            enabled_by_default,
            platform_enabled_by_default: platform,
            overwrite: true,
            conflicts_with: Vec::new(),
            dependencies: Vec::<ManifestDependency>::new(),
            profiles: Vec::new(),
        }
    }

    fn test_manifest() -> Manifest {
        Manifest {
            server_id: "s1".to_string(),
            channel: "stable".to_string(),
            build_key: "b1".to_string(),
            build_name: "Pack".to_string(),
            mc_version: "1.21.1".to_string(),
            loader: LoaderKindDomain::Fabric,
            files: vec![
                test_file("mod1", false, Some(true)),
                test_file("mod2", true, None),
            ],
            profiles: vec![ManifestProfile {
                profile_id: "perf".to_string(),
                required_tags: Vec::new(),
            }],
            cdn_hosts: Vec::new(),
            external_mod_policy: crate::modpack::manifest::ExternalModPolicy::AuditOnly,
            jvm_policy: None,
        }
    }

    fn test_key() -> InstanceKey {
        InstanceKey {
            server_id: "s1".to_string(),
            build_key: "b1".to_string(),
            loader: "fabric".to_string(),
        }
    }

    fn test_actor(fs: Arc<FakeFileSystem>) -> GameDirActor {
        GameDirActor::spawn(fs, DataPaths::new(PathBuf::from("data")))
    }

    #[tokio::test]
    async fn toggle_persists_across_restart_and_generation_grows() {
        let fs = Arc::new(FakeFileSystem::new());
        let actor = test_actor(fs.clone());
        let key = test_key();
        let manifest = test_manifest();

        let defaults = actor.get_choices(&key, &manifest).await.unwrap();
        assert_eq!(defaults.enabled.get("mod1"), Some(&true), "platform default выигрывает");
        assert_eq!(defaults.enabled.get("mod2"), Some(&true));
        assert_eq!(defaults.generation, 0);

        let after1 = actor.set_enabled(&key, "mod1".to_string(), false).await.unwrap();
        assert_eq!(after1.generation, 1);
        let after2 = actor.set_enabled(&key, "mod2".to_string(), false).await.unwrap();
        assert_eq!(after2.generation, 2);

        let restarted = test_actor(fs);
        let loaded = restarted.get_choices(&key, &manifest).await.unwrap();
        assert_eq!(loaded.generation, 2);
        assert_eq!(loaded.enabled.get("mod1"), Some(&false));
        assert_eq!(loaded.enabled.get("mod2"), Some(&false));
    }

    #[tokio::test]
    async fn unknown_mod_is_not_found_and_state_unchanged() {
        let fs = Arc::new(FakeFileSystem::new());
        let actor = test_actor(fs);
        let key = test_key();
        let manifest = test_manifest();
        let _ = actor.get_choices(&key, &manifest).await.unwrap();

        let err = actor
            .set_enabled(&key, "ghost".to_string(), true)
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::NotFound);
        assert_eq!(err.code, "modpack.unknown_mod");
        let after = actor.get_choices(&key, &manifest).await.unwrap();
        assert_eq!(after.generation, 0, "generation не должна расти на ошибке");
    }

    #[tokio::test]
    async fn select_profile_persists_and_unknown_rejected() {
        let fs = Arc::new(FakeFileSystem::new());
        let actor = test_actor(fs.clone());
        let key = test_key();
        let manifest = test_manifest();
        let _ = actor.get_choices(&key, &manifest).await.unwrap();

        actor.select_profile(&key, "perf".to_string()).await.unwrap();
        assert_eq!(
            actor.selected_profile(&key).await.unwrap(),
            Some("perf".to_string())
        );
        let err = actor
            .select_profile(&key, "nope".to_string())
            .await
            .unwrap_err();
        assert_eq!(err.code, "modpack.unknown_profile");
        assert_eq!(
            actor.selected_profile(&key).await.unwrap(),
            Some("perf".to_string()),
            "неизвестный профиль не меняет состояние"
        );

        let restarted = test_actor(fs);
        assert_eq!(
            restarted.selected_profile(&key).await.unwrap(),
            Some("perf".to_string())
        );
    }

    struct StubToken;

    #[async_trait::async_trait]
    impl crate::modpack::manifest::ManifestTokenSource for StubToken {
        async fn launcher_token(&self) -> crate::error::Result<Option<String>> {
            Ok(Some("tok".to_string()))
        }
    }

    struct SyncHarness {
        actor: GameDirActor,
        pool: Arc<crate::downloader::DownloadPool>,
        journal_store: Arc<dyn crate::ports::local_store::LocalStore>,
        sha: Arc<crate::modpack::sha_index::ShaIndexStore>,
        registry: Arc<crate::operations::OperationRegistry>,
    }

    fn sync_manifest(contents: &[(&str, &[u8])]) -> Manifest {
        let mut manifest = test_manifest();
        manifest.files = contents
            .iter()
            .enumerate()
            .map(|(i, (name, bytes))| {
                let mut f = test_file(&format!("mod{i}"), true, None);
                f.path = format!("mods/{name}.jar");
                f.url = format!("https://cdn.example/{}", f.path);
                f.size = bytes.len() as u64;
                f.blake3 = Some(blake3::hash(bytes).to_hex().to_string());
                f
            })
            .collect();
        manifest
    }

    fn sync_harness(
        fake: FakeHttpClient,
        fs: Arc<FakeFileSystem>,
        manifest: &Manifest,
    ) -> SyncHarness {
        use crate::backend::{AllowlistPolicy, BackendClient};
        use crate::downloader::{DownloadPool, Downloader};
        use crate::modpack::manifest::{ManifestApiMode, ManifestFetcher};
        use crate::modpack::sha_index::ShaIndexStore;
        use crate::operations::OperationRegistry;
        use crate::ports::clock::ManualClock;
        use crate::ports::fake::{FakeDnsResolver, InMemoryLocalStore};
        use crate::ports::idgen::DeterministicIdGen;

        let _ = manifest;
        let paths = DataPaths::new(PathBuf::from("data"));
        let resolver = FakeDnsResolver::new();
        resolver.add("cdn.example", vec!["93.184.216.34".parse().unwrap()]);
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec!["cdn.example".to_string(), "127.0.0.1".to_string()],
                allow_private_dev: true,
            },
            Arc::new(resolver),
        ));
        let clock: Arc<dyn crate::ports::clock::Clock> =
            Arc::new(ManualClock::new(1_000));
        let pool = Arc::new(DownloadPool::new(1));
        let journal_store: Arc<dyn crate::ports::local_store::LocalStore> =
            Arc::new(InMemoryLocalStore::new());
        let sha = Arc::new(ShaIndexStore::new(journal_store.clone()));
        let fetcher = Arc::new(ManifestFetcher::new(
            backend.clone(),
            fs.clone(),
            paths.clone(),
            clock.clone(),
            "http://127.0.0.1:8080".to_string(),
            Arc::new(StubToken),
            ManifestApiMode::New,
        ));
        let registry = Arc::new(OperationRegistry::new(Arc::new(DeterministicIdGen::new(4))));
        let actor = GameDirActor::spawn_with_sync(
            fs.clone(),
            paths.clone(),
            SyncDeps {
                fetcher,
                backend,
                sha_index: sha.clone(),
                pool: pool.clone(),
                clock,
                idgen: Arc::new(DeterministicIdGen::new(3)),
                registry: registry.clone(),
                logs: None,
                settings: None,
                journal_store: journal_store.clone(),
            },
        );
        SyncHarness { actor, pool, journal_store, sha, registry }
    }

    fn manifest_route_json(manifest: &Manifest) -> Vec<u8> {
        serde_json::to_vec(manifest).unwrap()
    }

    async fn wait_op(registry: &crate::operations::OperationRegistry, op: &str) -> crate::operations::OperationSnapshotDomain {
        for _ in 0..600 {
            if let Some(snap) = registry.snapshot(op) {
                if snap.state != "running" {
                    return snap;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("операция {op} не завершилась");
    }

    #[tokio::test]
    async fn kill_mid_sync_recovers_by_replanning() {
        use crate::modpack::executor::SyncJournal;
        use crate::modpack::sha_index::{save_managed, ManagedEntry, ManagedMap, ShaIndexEntry};

        let contents: [(&str, &[u8]); 3] = [("a", b"content-a"), ("b", b"content-b"), ("c", b"content-c")];
        let manifest = sync_manifest(&contents);
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/manifest",
            200,
            vec![],
            vec![manifest_route_json(&manifest)],
        );
        for (name, bytes) in &contents {
            fake.add_route(
                "GET",
                &format!("https://cdn.example/mods/{name}.jar"),
                200,
                vec![],
                vec![bytes.to_vec()],
            );
        }
        let fs = Arc::new(FakeFileSystem::new());
        let h = sync_harness(fake.clone(), fs.clone(), &manifest);
        let key = test_key();
        let paths = DataPaths::new(PathBuf::from("data"));
        let base = paths.instance_dir(&key);

        // Праймим актор и «применяем» файл A до убийства остального синка.
        let _ = h.actor.get_choices(&key, &manifest).await.unwrap();
        fs.seed_file(base.join("mods/a.jar"), b"content-a".to_vec());
        let meta_a = fs.metadata(&base.join("mods/a.jar")).await.unwrap().unwrap();
        h.sha
            .record(
                "s1/b1/fabric",
                &ShaIndexEntry {
                    path: "mods/a.jar".to_string(),
                    size: meta_a.size,
                    mtime_ms: meta_a.mtime_ms,
                    blake3: Some(blake3::hash(b"content-a").to_hex().to_string()),
                    sha1: None,
                },
            )
            .await
            .unwrap();
        let mut managed = ManagedMap::new();
        managed.insert(
            "mods/a.jar".to_string(),
            ManagedEntry {
                blake3: Some(blake3::hash(b"content-a").to_hex().to_string()),
                sha1: None,
                size: meta_a.size,
                applied_at_ms: 1,
            },
        );
        save_managed(&*fs, &paths.managed_files(&key), &managed).await.unwrap();
        // Остаток убийства: temp-файл загрузки B.
        fs.seed_file(base.join("mods/b.jar.download-deadbeef"), b"partial".to_vec());
        // Журнал intent от «убитой» операции.
        let journal = SyncJournal::new(h.journal_store.clone(), &key, "op-killed");
        journal.write_state("intent", 0, "deadbeef").await.unwrap();
        // Кэш манифеста для replay: fetch через fetcher первого актора.
        let deps_fetcher = {
            // fetcher внутри deps недоступен снаружи — повторяем fetch отдельным
            // актором через sync_now нельзя (убьёт); пишем кэш напрямую.
            let cache = crate::modpack::manifest::ManifestCache {
                fetched_at_ms: 1_000,
                etag: None,
                server_id: "s1".to_string(),
                manifest: manifest.clone(),
            };
            let bytes = serde_json::to_vec(&cache).unwrap();
            fs.write_atomic(&paths.manifest_cache(&key), &bytes, 0o600).await.unwrap();
            ()
        };
        let _ = deps_fetcher;

        // «Рестарт»: новый актор на тех же хранилищах.
        let restarted = {
            // Пересоздаём harness-актор с тем же fs/store через sync_harness-путь:
            // journal/sha stores общие через h, поэтому берём h.actor как есть —
            // replay_on_start не зависит от in-memory состояния манифестов.
            h.actor.clone()
        };
        restarted.replay_on_start().await.unwrap();

        assert_eq!(fs.file_bytes(&base.join("mods/a.jar")).unwrap(), b"content-a");
        assert_eq!(fs.file_bytes(&base.join("mods/b.jar")).unwrap(), b"content-b");
        assert_eq!(fs.file_bytes(&base.join("mods/c.jar")).unwrap(), b"content-c");
        assert!(
            !fs.keys().iter().any(|k| k.to_string_lossy().contains(".download-")),
            "temp не убран sweep'ом: {:?}",
            fs.keys()
        );
        let downloads_a = fake
            .requests()
            .iter()
            .filter(|r| r.url.contains("mods/a.jar"))
            .count();
        assert_eq!(downloads_a, 0, "применённое не должно качаться повторно");
        assert!(journal.read().await.unwrap().is_none(), "журнал должен быть очищен после commit");
    }

    #[tokio::test]
    async fn toggle_during_sync_is_queued_and_generation_replans() {
        let contents: [(&str, &[u8]); 2] = [("a", b"content-a"), ("b", b"content-b")];
        let manifest = sync_manifest(&contents);
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/manifest",
            200,
            vec![],
            vec![manifest_route_json(&manifest)],
        );
        for (name, bytes) in &contents {
            fake.add_route(
                "GET",
                &format!("https://cdn.example/mods/{name}.jar"),
                200,
                vec![],
                vec![bytes.to_vec()],
            );
        }
        let fs = Arc::new(FakeFileSystem::new());
        let h = sync_harness(fake, fs.clone(), &manifest);
        let key = test_key();
        let paths = DataPaths::new(PathBuf::from("data"));
        let base = paths.instance_dir(&key);
        let _ = h.actor.get_choices(&key, &manifest).await.unwrap();

        // Удерживаем единственный слот пула: синк встанет на download.
        let permit = h.pool.acquire(crate::downloader::DownloadPriority::Sync).await;
        let op = h.actor.sync_now(key.clone(), "stable".to_string()).await.unwrap();
        // Дожидаемся intent-журнала (apply стартовал и упёрся в пул).
        for _ in 0..600 {
            let journal = crate::modpack::executor::SyncJournal::new(
                h.journal_store.clone(),
                &key,
                &op,
            );
            if journal.read().await.unwrap().is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert!(
            h.actor.is_sync_active(&key).await,
            "синк уже не активен, snapshot={:?}",
            h.registry.snapshot(&op)
        );
        let queued_choices = h
            .actor
            .set_enabled(&key, "mod0".to_string(), false)
            .await
            .unwrap();
        assert_eq!(queued_choices.enabled.get("mod0"), Some(&true), "toggle в очереди ещё не применён");
        assert_eq!(queued_choices.generation, 0);

        drop(permit);
        let snap = wait_op(&h.registry, &op).await;
        assert_eq!(snap.state, "succeeded", "snapshot: {snap:?}");
        assert_eq!(snap.phase, "sync.done");

        // После синка toggle применён перепланированием: mod0 уехал в .dis.
        assert!(!fs.exists(&base.join("mods/a.jar")).await);
        assert_eq!(fs.file_bytes(&base.join("mods/a.jar.dis")).unwrap(), b"content-a");
        let choices = h.actor.get_choices(&key, &manifest).await.unwrap();
        assert_eq!(choices.enabled.get("mod0"), Some(&false));
        assert_eq!(choices.generation, 1);
    }

    #[test]
    fn profile_filter_keeps_common_and_own_files() {
        let mut common = test_file("common", true, None);
        common.profiles = Vec::new();
        let mut perf = test_file("perfmod", true, None);
        perf.profiles = vec!["perf".to_string()];
        let mut quality = test_file("qualmod", true, None);
        quality.profiles = vec!["quality".to_string()];
        let mut manifest = test_manifest();
        manifest.files = vec![common, perf, quality];

        let filtered = filter_manifest_for_profile(&manifest, Some("perf"));
        let ids: Vec<&str> = filtered.files.iter().map(|f| f.mod_id.as_str()).collect();
        assert_eq!(ids, vec!["common", "perfmod"]);
        assert_eq!(
            filter_manifest_for_profile(&manifest, None).files.len(),
            3
        );
    }
}

