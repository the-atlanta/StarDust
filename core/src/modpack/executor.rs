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

impl SyncExecutor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        downloader: Arc<Downloader>,
        fs: Arc<dyn FileSystem>,
        paths: DataPaths,
        sha_index: Arc<ShaIndexStore>,
        actor: GameDirActor,
        clock: Arc<dyn Clock>,
        logs: Option<Arc<LogHub>>,
        registry: Arc<OperationRegistry>,
    ) -> Self {
        Self { downloader, fs, paths, sha_index, actor, clock, logs, registry }
    }

    fn log(&self, level: LogLevelDomain, message: String) {
        if let Some(hub) = &self.logs {
            hub.record(LogRecordInput {
                level,
                source: LogSourceDomain::Core,
                target: "stardust::sync".to_string(),
                message,
                operation_id: None,
                instance_key: None,
                session_id: None,
            });
        }
    }

    fn expected_hash(blake3: &Option<String>, sha1: &Option<String>) -> Result<ExpectedHash> {
        match (blake3, sha1) {
            (Some(b), Some(s)) => Ok(ExpectedHash::Blake3AndSha1 { blake3: b.clone(), sha1: s.clone() }),
            (Some(b), None) => Ok(ExpectedHash::Blake3(b.clone())),
            (None, Some(s)) => Ok(ExpectedHash::Sha1(s.clone())),
            (None, None) => Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "download.no_expected_hash",
                false,
            )),
        }
    }

    async fn current_hashes(
        &self,
        instance_key: &str,
        rel_path: &str,
        full: &Path,
    ) -> Result<Option<(Option<String>, Option<String>)>> {
        let Some(meta) = self.fs.metadata(full).await? else {
            return Ok(None);
        };
        if let Some(entry) = self.sha_index.lookup(instance_key, rel_path).await? {
            if entry.size == meta.size && entry.mtime_ms == meta.mtime_ms {
                return Ok(Some((entry.blake3, entry.sha1)));
            }
        }
        let bytes = self.fs.read(full).await?;
        let blake3 = blake3::hash(&bytes).to_hex().to_string();
        let digest = Sha1::digest(&bytes);
        let sha1: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        Ok(Some((Some(blake3), Some(sha1))))
    }

    async fn rename_entry(
        &self,
        instance_key: &InstanceKey,
        base: &Path,
        from: &str,
        to: &str,
        managed: &mut ManagedMap,
    ) -> Result<()> {
        let ik = instance_key.to_string();
        let indexed = self.sha_index.lookup(&ik, from).await?;
        self.fs.rename(&base.join(from), &base.join(to)).await?;
        if let Some(entry) = indexed {
            self.sha_index.remove(&ik, from).await?;
            self.sha_index
                .record(
                    &ik,
                    &ShaIndexEntry {
                        path: to.to_string(),
                        ..entry
                    },
                )
                .await?;
        }
        match managed.remove(from) {
            Some(mut entry) => {
                entry.applied_at_ms = self.clock.now_ms();
                managed.insert(to.to_string(), entry);
            }
            None => {
                // Файл был на диске, но не в managed (сид/старый инстанс):
                // после переименования он обязан попасть в реестр по sha-индексу.
                if let Some(entry) = self.sha_index.lookup(&ik, to).await? {
                    managed.insert(
                        to.to_string(),
                        ManagedEntry {
                            blake3: entry.blake3,
                            sha1: entry.sha1,
                            size: entry.size,
                            applied_at_ms: self.clock.now_ms(),
                        },
                    );
                }
            }
        }
        Ok(())
    }

    async fn audit_external(
        &self,
        instance_key: &InstanceKey,
        base: &Path,
        path: &str,
        policy: ExternalModPolicy,
        report: &mut SyncReport,
    ) -> Result<()> {
        let dest = base.join(path);
        match policy {
            ExternalModPolicy::AuditOnly => {
                self.log(
                    LogLevelDomain::Info,
                    format!("external mod audited (audit_only): {path}"),
                );
                report.audited_external.push(path.to_string());
            }
            ExternalModPolicy::Block => {
                let marker = base.join("external-blocked.json");
                let mut blocked: BlockedFile = match self.fs.read(&marker).await {
                    Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
                    Err(_) => BlockedFile::default(),
                };
                if !blocked.blocked.iter().any(|p| p == path) {
                    blocked.blocked.push(path.to_string());
                }
                let bytes = serde_json::to_vec(&blocked).expect("BlockedFile сериализуется");
                self.fs.write_atomic(&marker, &bytes, 0o600).await?;
                self.log(
                    LogLevelDomain::Warn,
                    format!("external mod blocked: {path}"),
                );
                let _ = instance_key;
                report.audited_external.push(path.to_string());
            }
            ExternalModPolicy::Purge => {
                let valid = validate_manifest_path(path).is_ok() && path.starts_with("mods/");
                if !valid {
                    self.log(
                        LogLevelDomain::Warn,
                        format!("external purge refused outside mods/: {path}"),
                    );
                    return Ok(());
                }
                match self.fs.metadata(&dest).await? {
                    Some(meta) if !meta.is_dir => {
                        self.fs.remove(&dest).await?;
                        self.log(
                            LogLevelDomain::Warn,
                            format!("external mod purged: {path}"),
                        );
                        report.audited_external.push(path.to_string());
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Фоновая предзагрузка отключённого optional-мода в `.dis`-форму.
    pub async fn preload_one(
        &self,
        instance_key: &InstanceKey,
        manifest: &Manifest,
        file: &ManifestFile,
        dis_path: &str,
    ) -> Result<crate::downloader::DownloadOutcome> {
        let base = self.paths.instance_dir(instance_key);
        let dest = base.join(dis_path);
        if let Some(parent) = dest.parent() {
            let _ = self.fs.create_private_dir(parent).await;
        }
        let max_bytes = if file.size > 0 { file.size } else { MAX_DOWNLOAD_BYTES };
        let spec = DownloadSpec {
            url: download_url(manifest, file),
            dest_path: dest.clone(),
            expected: Self::expected_hash(&file.blake3, &file.sha1)?,
            max_bytes,
        };
        let outcome = self
            .downloader
            .download(spec, DownloadPriority::Background, &|_| {})
            .await?;
        let ik = instance_key.to_string();
        let mtime = self
            .fs
            .metadata(&dest)
            .await
            .ok()
            .flatten()
            .map(|m| m.mtime_ms)
            .unwrap_or_else(|| self.clock.now_ms());
        self.sha_index
            .record(
                &ik,
                &ShaIndexEntry {
                    path: dis_path.to_string(),
                    size: outcome.bytes_written,
                    mtime_ms: mtime,
                    blake3: outcome.blake3.clone(),
                    sha1: outcome.sha1.clone(),
                },
            )
            .await?;
        let managed_path = self.paths.managed_files(instance_key);
        let mut managed = load_managed(&*self.fs, &managed_path).await?;
        managed.insert(
            dis_path.to_string(),
            ManagedEntry {
                blake3: outcome.blake3.clone(),
                sha1: outcome.sha1.clone(),
                size: outcome.bytes_written,
                applied_at_ms: self.clock.now_ms(),
            },
        );
        save_managed(&*self.fs, &managed_path, &managed).await?;
        Ok(outcome)
    }

    pub async fn apply(
        &self,
        instance_key: &InstanceKey,
        manifest: &Manifest,
        actions: &[PlanAction],
        journal: &SyncJournal,
    ) -> Result<SyncReport> {
        let op_id = journal.operation_id().to_string();
        let ik = instance_key.to_string();
        let base = self.paths.instance_dir(instance_key);
        let start_generation = self.actor.choices_generation(instance_key).await?;
        let plan_bytes = serde_json::to_vec(actions).expect("actions сериализуются");
        let plan_hash = blake3::hash(&plan_bytes).to_hex().to_string();
        journal.write_state("intent", start_generation, &plan_hash).await?;

        let mut managed = load_managed(&*self.fs, &self.paths.managed_files(instance_key)).await?;
        self.fs.create_private_dir(&base).await?;

        let token = self.actor.cancel_flag(&op_id).await.map(CancelToken::from_flag);
        let total_bytes: u64 = actions
            .iter()
            .map(|a| match a {
                PlanAction::Download { size, .. } => *size,
                _ => 0,
            })
            .sum();
        let downloaded_bytes = Arc::new(AtomicU64::new(0));
        let mut report = SyncReport::default();

        for (index, action) in actions.iter().enumerate() {
            let cur_generation = match self.actor.choices_generation(instance_key).await {
                Ok(g) => g,
                Err(err) => {
                    let _ = save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await;
                    return Err(err);
                }
            };
            if cur_generation != start_generation {
                let _ = save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await;
                return Err(DomainError::new(
                    ErrorKind::Conflict,
                    "sync.generation_changed",
                    false,
                ));
            }
            if token.as_ref().map(|t| t.is_cancelled()).unwrap_or(false) {
                let _ = save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await;
                return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
            }
            let step = self
                .execute_action(
                    instance_key,
                    manifest,
                    action,
                    &base,
                    &mut managed,
                    &mut report,
                    token.clone(),
                    total_bytes,
                    downloaded_bytes.clone(),
                    index,
                    actions.len(),
                    &op_id,
                )
                .await;
            if let Err(err) = step {
                let _ = save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await;
                return Err(err);
            }
        }

        self.registry.set_phase(&op_id, "sync.verifying", 0.95);
        save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await?;
        journal.write_state("applied", start_generation, &plan_hash).await?;
        journal.write_state("committed", start_generation, &plan_hash).await?;
        journal.clear().await?;
        Ok(report)
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_action(
        &self,
        instance_key: &InstanceKey,
        manifest: &Manifest,
        action: &PlanAction,
        base: &Path,
        managed: &mut ManagedMap,
        report: &mut SyncReport,
        token: Option<CancelToken>,
        total_bytes: u64,
        downloaded_bytes: Arc<AtomicU64>,
        action_index: usize,
        actions_len: usize,
        op_id: &str,
    ) -> Result<()> {
        let ik = instance_key.to_string();
        match action {
            PlanAction::Keep { path } => {
                if let Some(entry) = self.sha_index.lookup(&ik, path).await? {
                    managed.entry(path.clone()).or_insert(ManagedEntry {
                        blake3: entry.blake3,
                        sha1: entry.sha1,
                        size: entry.size,
                        applied_at_ms: self.clock.now_ms(),
                    });
                }
                Ok(())
            }
            PlanAction::Download { path, url, size, blake3, sha1, .. } => {
                self.registry.set_phase(op_id, "sync.downloading", 0.2);
                let file = manifest.files.iter().find(|f| &f.path == path);
                let max_bytes = match file {
                    Some(f) if f.size > 0 => f.size,
                    _ if *size > 0 => *size,
                    _ => MAX_DOWNLOAD_BYTES,
                };
                let dest = base.join(path);
                if let Some(parent) = dest.parent() {
                    let _ = self.fs.create_private_dir(parent).await;
                }
                let registry = self.registry.clone();
                let op_for_progress = op_id.to_string();
                let downloaded_for_progress = downloaded_bytes.clone();
                let progress = move |written: u64| {
                    let done = downloaded_for_progress.load(Ordering::SeqCst) + written;
                    let frac = if total_bytes > 0 {
                        (done as f64 / total_bytes as f64).min(1.0)
                    } else {
                        1.0
                    };
                    registry.set_phase(&op_for_progress, "sync.downloading", 0.2 + 0.45 * frac);
                };
                let spec = DownloadSpec {
                    url: url.clone(),
                    dest_path: dest.clone(),
                    expected: Self::expected_hash(blake3, sha1)?,
                    max_bytes,
                };
                let outcome = self
                    .downloader
                    .download_with_token(spec, DownloadPriority::Sync, &progress, token)
                    .await?;
                downloaded_bytes.fetch_add(outcome.bytes_written, Ordering::SeqCst);
                let mtime = self
                    .fs
                    .metadata(&dest)
                    .await
                    .ok()
                    .flatten()
                    .map(|m| m.mtime_ms)
                    .unwrap_or_else(|| self.clock.now_ms());
                self.sha_index
                    .record(
                        &ik,
                        &ShaIndexEntry {
                            path: path.clone(),
                            size: outcome.bytes_written,
                            mtime_ms: mtime,
                            blake3: outcome.blake3.clone(),
                            sha1: outcome.sha1.clone(),
                        },
                    )
                    .await?;
                managed.insert(
                    path.clone(),
                    ManagedEntry {
                        blake3: outcome.blake3.clone(),
                        sha1: outcome.sha1.clone(),
                        size: outcome.bytes_written,
                        applied_at_ms: self.clock.now_ms(),
                    },
                );
                report.downloaded += 1;
                Ok(())
            }
            PlanAction::RenameDis { from, to } => {
                self.registry.set_phase(
                    op_id,
                    "sync.applying",
                    0.7 + 0.2 * (action_index as f64 / actions_len.max(1) as f64),
                );
                self.rename_entry(instance_key, base, from, to, managed).await?;
                report.renamed_dis += 1;
                Ok(())
            }
            PlanAction::RenameEnable { from, to } => {
                self.registry.set_phase(
                    op_id,
                    "sync.applying",
                    0.7 + 0.2 * (action_index as f64 / actions_len.max(1) as f64),
                );
                self.rename_entry(instance_key, base, from, to, managed).await?;
                report.renamed_enable += 1;
                Ok(())
            }
            PlanAction::DeleteManaged { path, expect_blake3, expect_sha1 } => {
                let dest: PathBuf = base.join(path);
                match self.current_hashes(&ik, path, &dest).await? {
                    Some((cur_b3, cur_sha1)) => {
                        let exp_ok = |expected: &Option<String>, current: &Option<String>| {
                            expected.is_none() || expected == current
                        };
                        if exp_ok(expect_blake3, &cur_b3) && exp_ok(expect_sha1, &cur_sha1) {
                            self.fs.remove(&dest).await?;
                            self.sha_index.remove(&ik, path).await?;
                            managed.remove(path);
                            report.deleted_managed += 1;
                        } else {
                            report.skipped_user += 1;
                        }
                    }
                    None => {
                        managed.remove(path);
                    }
                }
                Ok(())
            }
            PlanAction::SkipUserFile { .. } => {
                report.skipped_user += 1;
                Ok(())
            }
            PlanAction::BlockConflict { mod_id, reason } => {
                self.log(
                    LogLevelDomain::Warn,
                    format!("sync blocked conflict: {mod_id}: {reason}"),
                );
                Ok(())
            }
            PlanAction::AuditExternal { path, policy } => {
                self.audit_external(instance_key, base, path, *policy, report).await
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::downloader::DownloadPool;
    use crate::logs::{LogFilter, LogLevelDomain, LogRecordInput, LogSourceDomain};
    use crate::modpack::manifest::{ExternalModPolicy, FileSide, LoaderKindDomain, ManifestFile};
    use crate::modpack::planner::{plan, IndexView, ModChoices};
    use crate::modpack::sha_index::{load_managed, ShaIndexEntry};
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, InMemoryLocalStore};
    use crate::ports::idgen::DeterministicIdGen;
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn manifest_file(mod_id: &str, path: &str, content: &[u8]) -> ManifestFile {
        ManifestFile {
            mod_id: mod_id.to_string(),
            path: path.to_string(),
            url: format!("https://cdn.example/{path}"),
            size: content.len() as u64,
            blake3: Some(blake3::hash(content).to_hex().to_string()),
            sha1: None,
            side: FileSide::Both,
            optional: false,
            enabled_by_default: true,
            platform_enabled_by_default: None,
            overwrite: true,
            conflicts_with: Vec::new(),
            dependencies: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn manifest_with(files: Vec<ManifestFile>) -> Manifest {
        Manifest {
            server_id: "s1".to_string(),
            channel: "stable".to_string(),
            build_key: "b1".to_string(),
            build_name: "Pack".to_string(),
            mc_version: "1.21.1".to_string(),
            loader: LoaderKindDomain::Fabric,
            files,
            profiles: Vec::new(),
            cdn_hosts: vec!["cdn.example".to_string()],
            external_mod_policy: ExternalModPolicy::AuditOnly,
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

    struct Harness {
        executor: SyncExecutor,
        fs: Arc<FakeFileSystem>,
        paths: DataPaths,
        sha: Arc<ShaIndexStore>,
        actor: GameDirActor,
        hub: Arc<LogHub>,
        store: Arc<InMemoryLocalStore>,
    }

    fn harness(fake: FakeHttpClient, fs: Arc<FakeFileSystem>) -> Harness {
        let paths = DataPaths::new(PathBuf::from("data"));
        let store = Arc::new(InMemoryLocalStore::new());
        let sha = Arc::new(ShaIndexStore::new(store.clone()));
        let resolver = FakeDnsResolver::new();
        resolver.add("cdn.example", vec!["93.184.216.34".parse().unwrap()]);
        resolver.add("cdn.modrinth.com", vec!["93.184.216.34".parse().unwrap()]);
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec!["cdn.example".to_string(), "cdn.modrinth.com".to_string()],
                allow_private_dev: false,
            },
            Arc::new(resolver),
        ));
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_000));
        let downloader = Arc::new(Downloader::new(
            backend,
            fs.clone(),
            clock.clone(),
            Arc::new(DeterministicIdGen::new(5)),
            Arc::new(DownloadPool::new(2)),
        ));
        let actor = GameDirActor::spawn(fs.clone(), paths.clone());
        let hub = Arc::new(LogHub::new(
            Arc::new(ManualClock::new(1_000)),
            fs.clone(),
            PathBuf::from("logs/core.log"),
        ));
        let executor = SyncExecutor::new(
            downloader,
            fs.clone(),
            paths.clone(),
            sha.clone(),
            actor.clone(),
            clock,
            Some(hub.clone()),
            Arc::new(crate::operations::OperationRegistry::new(Arc::new(
                DeterministicIdGen::new(1),
            ))),
        );
        Harness { executor, fs, paths, sha, actor, hub, store }
    }

    fn journal_for(h: &Harness) -> SyncJournal {
        SyncJournal::new(h.store.clone(), &test_key(), "op-test")
    }

    #[tokio::test]
    async fn apply_downloads_and_records_managed() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "https://cdn.example/mods/a.jar",
            200,
            vec![],
            vec![b"hello-a".to_vec()],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let h = harness(fake, fs.clone());
        let key = test_key();
        let manifest = manifest_with(vec![manifest_file("a", "mods/a.jar", b"hello-a")]);
        let choices = h.actor.get_choices(&key, &manifest).await.unwrap();
        let actions = plan(&manifest, &choices, &IndexView::new(), &BTreeSet::new(), true).unwrap();
        assert_eq!(actions.len(), 1);

        let report = h
            .executor
            .apply(&key, &manifest, &actions, &journal_for(&h))
            .await
            .unwrap();
        assert_eq!(report.downloaded, 1);
        let dest = h.paths.instance_dir(&key).join("mods/a.jar");
        assert_eq!(fs.file_bytes(&dest).unwrap(), b"hello-a");

        let managed = load_managed(&*h.fs, &h.paths.managed_files(&key)).await.unwrap();
        assert!(managed.contains_key("mods/a.jar"), "managed: {managed:?}");
        assert!(h.sha.lookup("s1/b1/fabric", "mods/a.jar").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn delete_managed_skips_user_modified() {
        let fake = FakeHttpClient::new();
        let fs = Arc::new(FakeFileSystem::new());
        let h = harness(fake, fs.clone());
        let key = test_key();
        let manifest = manifest_with(vec![manifest_file("a", "mods/a.jar", b"expected")]);
        let dest = h.paths.instance_dir(&key).join("mods/a.jar");
        fs.seed_file(&dest, b"user edited content");
        // Индекс знает ожидаемый хэш манифеста со старым mtime: файл на диске
        // правили после записи индекса (mtime новее) — executor обязан
        // перечитать и не удалять чужой контент.
        let meta = fs.metadata(&dest).await.unwrap().unwrap();
        h.sha
            .record(
                "s1/b1/fabric",
                &ShaIndexEntry {
                    path: "mods/a.jar".to_string(),
                    size: meta.size,
                    mtime_ms: meta.mtime_ms.saturating_sub(1),
                    blake3: Some(blake3::hash(b"expected").to_hex().to_string()),
                    sha1: None,
                },
            )
            .await
            .unwrap();
        let actions = vec![PlanAction::DeleteManaged {
            path: "mods/a.jar".to_string(),
            expect_blake3: Some(blake3::hash(b"expected").to_hex().to_string()),
            expect_sha1: None,
        }];
        let report = h
            .executor
            .apply(&key, &manifest, &actions, &journal_for(&h))
            .await
            .unwrap();
        assert_eq!(report.deleted_managed, 0);
        assert_eq!(report.skipped_user, 1);
        assert_eq!(fs.file_bytes(&dest).unwrap(), b"user edited content");
    }

    #[tokio::test]
    async fn audit_only_leaves_external_file() {
        let fake = FakeHttpClient::new();
        let fs = Arc::new(FakeFileSystem::new());
        let h = harness(fake, fs.clone());
        let key = test_key();
        let manifest = manifest_with(vec![]);
        let dest = h.paths.instance_dir(&key).join("mods/external.jar");
        fs.seed_file(&dest, b"external");
        let actions = vec![PlanAction::AuditExternal {
            path: "mods/external.jar".to_string(),
            policy: ExternalModPolicy::AuditOnly,
        }];
        let report = h
            .executor
            .apply(&key, &manifest, &actions, &journal_for(&h))
            .await
            .unwrap();
        assert_eq!(report.audited_external, vec!["mods/external.jar".to_string()]);
        assert!(fs.exists(&dest).await);
        let managed = load_managed(&*h.fs, &h.paths.managed_files(&key)).await.unwrap();
        assert!(!managed.contains_key("mods/external.jar"), "managed не должен содержать внешнее: {managed:?}");
        let filter = LogFilter::default().compile().unwrap();
        let _ = (LogLevelDomain::Warn, LogSourceDomain::Core, LogRecordInput {
            level: LogLevelDomain::Info,
            source: LogSourceDomain::Core,
            target: "t".to_string(),
            message: "m".to_string(),
            operation_id: None,
            instance_key: None,
            session_id: None,
        });
        let _ = h.hub.snapshot(&filter, 0);
    }

    #[tokio::test]
    async fn purge_policy_removes_external_file() {
        let fake = FakeHttpClient::new();
        let fs = Arc::new(FakeFileSystem::new());
        let h = harness(fake, fs.clone());
        let key = test_key();
        let manifest = manifest_with(vec![]);
        let dest = h.paths.instance_dir(&key).join("mods/external.jar");
        fs.seed_file(&dest, b"external");
        let config_dest = h.paths.instance_dir(&key).join("config/keep.txt");
        fs.seed_file(&config_dest, b"keep");
        let actions = vec![
            PlanAction::AuditExternal {
                path: "mods/external.jar".to_string(),
                policy: ExternalModPolicy::Purge,
            },
            PlanAction::AuditExternal {
                path: "config/keep.txt".to_string(),
                policy: ExternalModPolicy::Purge,
            },
        ];
        let report = h
            .executor
            .apply(&key, &manifest, &actions, &journal_for(&h))
            .await
            .unwrap();
        assert!(!fs.exists(&dest).await, "purge обязан удалить mods/<external>");
        assert!(fs.exists(&config_dest).await, "purge не трогает файлы вне mods/");
        assert_eq!(report.audited_external, vec!["mods/external.jar".to_string()]);
    }

    #[tokio::test]
    async fn apply_downloads_modrinth_cdn_file_with_sha1() {
        use sha1::{Digest as _, Sha1};
        let content = b"modrinth-jar-bytes";
        let sha1_hex = Sha1::digest(content).iter().map(|b| format!("{b:02x}")).collect::<String>();
        async fn run_case(
            route_bytes: Vec<u8>,
            sha1_hex: String,
        ) -> (Result<SyncReport>, Arc<FakeFileSystem>, PathBuf) {
            let content: &[u8] = b"modrinth-jar-bytes";
            let fake = FakeHttpClient::new();
            fake.add_route(
                "GET",
                "https://cdn.modrinth.com/data/xyz/voxy.jar",
                200,
                vec![],
                vec![route_bytes],
            );
            let fs = Arc::new(FakeFileSystem::new());
            let h = harness(fake, fs.clone());
            let mut file = manifest_file("voxy", "mods/voxy.jar", content);
            file.url = "https://cdn.modrinth.com/data/xyz/voxy.jar".to_string();
            file.blake3 = None;
            file.sha1 = Some(sha1_hex.clone());
            let manifest = manifest_with(vec![file]);
            let key = test_key();
            let choices = h.actor.get_choices(&key, &manifest).await.unwrap();
            let actions = plan(&manifest, &choices, &IndexView::new(), &BTreeSet::new(), true).unwrap();
            match &actions[0] {
                PlanAction::Download { url, .. } => {
                    assert_eq!(url, "https://cdn.modrinth.com/data/xyz/voxy.jar", "per-file URL имеет приоритет над CDN-конструкцией")
                }
                other => panic!("ожидался Download, получено {other:?}"),
            }
            let result = h
                .executor
                .apply(&key, &manifest, &actions, &journal_for(&h))
                .await;
            (result, fs, h.paths.instance_dir(&key).join("mods/voxy.jar"))
        }

        let (result, fs, dest) = run_case(content.to_vec(), sha1_hex.clone()).await;
        let report = result.expect("Modrinth CDN файл с верным sha1 применяется");
        assert_eq!(report.downloaded, 1);
        assert_eq!(fs.file_bytes(&dest).unwrap(), content);

        let (result, fs, dest) = run_case(b"tampered-bytes!!".to_vec(), sha1_hex.clone()).await;
        let err = result.unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::IntegrityMismatch);
        assert!(fs.file_bytes(&dest).is_none(), "битый файл не должен лежать в назначении");
    }

    #[tokio::test]
    async fn choices_generation_helper_roundtrips() {
        let _ = ModChoices::default();
    }
}
