//! LaunchActor: автомат запуска игры (гейты до скачиваний, фазы weighted
//! progress, watchdog по тройке процесса). Токен ygg идёт только в argv
//! игры — никогда в логи, снапшоты и ошибки.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::{mpsc, Mutex as AsyncMutex};

use crate::auth::session::SessionActor;
use crate::downloader::Downloader;
use crate::error::{DomainError, ErrorKind, Result};
use crate::java::args::{build_jvm_args, merge_policy, BuildArgsInput, GcCollector, JvmArgPolicy, JvmPreset};
use crate::java::resolver::JavaResolver;
use crate::loaders::loader_installer;
use crate::logs::LogHub;
use crate::minecraft::catalog::MinecraftCatalog;
use crate::minecraft::crash_detect::{classify_exit, ExitInput, LaunchOutcome};
use crate::minecraft::process_guard::{ProcessAlive, ProcessGuard};
use crate::modpack::actor::{filter_manifest_for_profile, GameDirActor};
use crate::modpack::manifest::ManifestFetcher;
use crate::modpack::planner::resolve_conflicts;
use crate::modpack::ModpackCore;
use crate::operations::{OperationRegistry, WeightedProgress};
use crate::paths::{DataPaths, InstanceKey};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::process::{ProcessRunner, SpawnSpec};
use crate::settings::SettingsActor;

pub const OFFLINE_STALE_LIMIT_MS: i64 = 7 * 24 * 3600 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchState {
    Idle,
    CheckingEnv,
    Syncing,
    PreparingRuntime,
    StartingProcess,
    Running,
    Stopping,
    ExitedNormal,
    Crashed,
    Failed,
    Cancelled,
}

impl LaunchState {
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            LaunchState::CheckingEnv
                | LaunchState::Syncing
                | LaunchState::PreparingRuntime
                | LaunchState::StartingProcess
                | LaunchState::Running
                | LaunchState::Stopping
        )
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            LaunchState::Idle => "idle",
            LaunchState::CheckingEnv => "checking_env",
            LaunchState::Syncing => "syncing",
            LaunchState::PreparingRuntime => "preparing_runtime",
            LaunchState::StartingProcess => "starting_process",
            LaunchState::Running => "running",
            LaunchState::Stopping => "stopping",
            LaunchState::ExitedNormal => "exited_normal",
            LaunchState::Crashed => "crashed",
            LaunchState::Failed => "failed",
            LaunchState::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LaunchRequestDomain {
    pub instance_key: InstanceKey,
    pub channel: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPrepareInfo {
    pub offline_stale: bool,
    pub cache_age_ms: u64,
    pub mc_version: String,
    pub loader: String,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaunchSnapshot {
    pub state: LaunchState,
    pub phase: String,
    pub progress: f64,
    pub operation_id: Option<String>,
    pub pid: Option<u32>,
    pub error: Option<DomainError>,
    pub offline_stale: bool,
    pub warnings: Vec<String>,
}

impl Default for LaunchSnapshot {
    fn default() -> Self {
        Self {
            state: LaunchState::Idle,
            phase: String::new(),
            progress: 0.0,
            operation_id: None,
            pid: None,
            error: None,
            offline_stale: false,
            warnings: Vec::new(),
        }
    }
}

#[async_trait]
pub trait SyncPort: Send + Sync {
    async fn sync_now(&self, key: InstanceKey, channel: String) -> Result<String>;
    async fn cancel_sync(&self, operation_id: &str) -> Result<()>;
}

pub struct GameDirSyncPort {
    pub actor: GameDirActor,
}

#[async_trait]
impl SyncPort for GameDirSyncPort {
    async fn sync_now(&self, key: InstanceKey, channel: String) -> Result<String> {
        self.actor.sync_now(key, channel).await
    }

    async fn cancel_sync(&self, operation_id: &str) -> Result<()> {
        self.actor.cancel_sync(operation_id).await
    }
}

pub fn required_java_major(mc_version: &str) -> u32 {
    let mut segments = mc_version.split('.').filter_map(|s| {
        let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse::<u32>().ok()
    });
    let major = segments.next().unwrap_or(1);
    let minor = segments.next().unwrap_or(0);
    let patch = segments.next().unwrap_or(0);
    if major != 1 || minor >= 22 {
        25
    } else if minor == 21 || (minor == 20 && patch >= 5) {
        21
    } else {
        17
    }
}

pub struct LaunchDeps {
    pub sync: Arc<dyn SyncPort>,
    pub java: Arc<JavaResolver>,
    pub catalog: Arc<MinecraftCatalog>,
    pub downloader: Arc<Downloader>,
    pub runner: Arc<dyn ProcessRunner>,
    pub guard: Arc<ProcessGuard>,
    pub settings: SettingsActor,
    pub registry: Arc<OperationRegistry>,
    pub clock: Arc<dyn Clock>,
    pub session: SessionActor,
    pub modpack: Arc<ModpackCore>,
    pub fs: Arc<dyn FileSystem>,
    pub paths: DataPaths,
    pub logs: Option<Arc<LogHub>>,
    pub diagnostics: Option<Arc<crate::diagnostics::CrashCollector>>,
}

struct LaunchInnerState {
    snapshot: LaunchSnapshot,
    subscribers: Vec<mpsc::Sender<LaunchSnapshot>>,
    cancel_flag: Option<Arc<AtomicBool>>,
    current_sync_op: Option<String>,
}

#[derive(Clone)]
pub struct LaunchActor {
    deps: Arc<LaunchDeps>,
    inner: Arc<AsyncMutex<LaunchInnerState>>,
}

impl LaunchActor {
    pub fn spawn(deps: LaunchDeps) -> Self {
        Self {
            deps: Arc::new(deps),
            inner: Arc::new(AsyncMutex::new(LaunchInnerState {
                snapshot: LaunchSnapshot::default(),
                subscribers: Vec::new(),
                cancel_flag: None,
                current_sync_op: None,
            })),
        }
    }

    async fn set_snapshot(&self, snapshot: LaunchSnapshot) {
        let mut guard = self.inner.lock().await;
        guard.snapshot = snapshot.clone();
        guard
            .subscribers
            .retain(|tx| tx.try_send(snapshot.clone()).is_ok());
    }

    async fn update_snapshot<F: FnOnce(&mut LaunchSnapshot)>(&self, f: F) {
        let snapshot = {
            let mut guard = self.inner.lock().await;
            f(&mut guard.snapshot);
            guard.snapshot.clone()
        };
        let mut guard = self.inner.lock().await;
        guard
            .subscribers
            .retain(|tx| tx.try_send(snapshot.clone()).is_ok());
    }

    pub async fn state(&self) -> LaunchSnapshot {
        self.inner.lock().await.snapshot.clone()
    }

    pub async fn subscribe_state(&self) -> mpsc::Receiver<LaunchSnapshot> {
        let (tx, rx) = mpsc::channel(64);
        let current = {
            let mut guard = self.inner.lock().await;
            let current = guard.snapshot.clone();
            guard.subscribers.push(tx.clone());
            current
        };
        let _ = tx.try_send(current);
        rx
    }

    fn phase(registry: &OperationRegistry, op: &str, phase: &str, progress: f64) {
        registry.set_phase(op, phase, progress);
    }

    async fn load_manifest(
        &self,
        req: &LaunchRequestDomain,
    ) -> Result<crate::modpack::manifest::ManifestStateInfo> {
        let fetcher = self.deps.modpack.fetcher.clone();
        let info = match fetcher.state(&req.instance_key).await? {
            Some(info)
                if req.channel.is_empty() || info.manifest.channel == req.channel =>
            {
                info
            }
            _ => fetcher.fetch(&req.instance_key, &req.channel).await?,
        };
        Ok(info)
    }

    fn warn_conflicts(&self, reasons: &[String]) {
        if let Some(hub) = &self.deps.logs {
            for reason in reasons {
                hub.record(crate::logs::LogRecordInput {
                    level: crate::logs::LogLevelDomain::Warn,
                    source: crate::logs::LogSourceDomain::Core,
                    target: "stardust::launch".to_string(),
                    message: format!("launch conflict warning: {reason}"),
                    operation_id: None,
                    instance_key: None,
                    session_id: None,
                });
            }
        }
    }

    async fn gate_conflicts(
        &self,
        req: &LaunchRequestDomain,
        manifest: &crate::modpack::manifest::Manifest,
    ) -> Result<Vec<(String, String)>> {
        let choices = self
            .deps
            .modpack
            .actor
            .get_choices(&req.instance_key, manifest)
            .await?;
        let selected = self
            .deps
            .modpack
            .actor
            .selected_profile(&req.instance_key)
            .await?;
        let filtered = filter_manifest_for_profile(manifest, selected.as_deref());
        let conflicts = resolve_conflicts(&filtered, &choices);
        let mut out = Vec::new();
        for action in &conflicts {
            if let crate::modpack::planner::PlanAction::BlockConflict { mod_id, reason } = action {
                if !out.iter().any(|(id, _)| id == mod_id) {
                    out.push((mod_id.clone(), reason.clone()));
                }
            }
        }
        Ok(out)
    }

    pub async fn prepare_launch(&self, req: LaunchRequestDomain) -> Result<LaunchPrepareInfo> {
        let info = self.load_manifest(&req).await?;
        let conflicts = self.gate_conflicts(&req, &info.manifest).await?;
        Ok(LaunchPrepareInfo {
            offline_stale: info.cache_age_ms > crate::modpack::manifest::MANIFEST_FRESH_TTL_MS as u64,
            cache_age_ms: info.cache_age_ms,
            mc_version: info.manifest.mc_version.clone(),
            loader: info.manifest.loader.as_str().to_string(),
            conflicts: conflicts.into_iter().map(|(id, _)| id).collect(),
        })
    }

    pub async fn launch(&self, req: LaunchRequestDomain) -> Result<String> {
        // Гейты до любых скачиваний и до регистрации операции.
        {
            let guard = self.inner.lock().await;
            if guard.snapshot.state.is_active() {
                return Err(DomainError::new(ErrorKind::Busy, "launch.busy", true));
            }
        }
        let info = self.load_manifest(&req).await?;
        let manifest = info.manifest.clone();
        if info.source == crate::modpack::manifest::ManifestSource::Cached
            && (info.cache_age_ms as i64) > OFFLINE_STALE_LIMIT_MS
        {
            return Err(DomainError::new(
                ErrorKind::OfflineStaleCache,
                "launch.offline_cache_expired",
                false,
            ));
        }
        // Конфликт модов — предупреждение, не отказ (решение владелицы):
        // запуск продолжается, причины уходят в snapshot/операцию и лог.
        let conflict_warnings: Vec<String> = self
            .gate_conflicts(&req, &manifest)
            .await?
            .into_iter()
            .map(|(_, reason)| reason)
            .collect();
        self.warn_conflicts(&conflict_warnings);
        let instance_dir = self.deps.paths.instance_dir(&req.instance_key);
        if self.fs_exists(&instance_dir.join("external-blocked.json")).await {
            return Err(DomainError::new(
                ErrorKind::Conflict,
                "launch.external_blocked",
                false,
            ));
        }
        // Неподдерживаемый загрузчик отклоняем до загрузок.
        let _installer = loader_installer(&manifest.loader)?;
        if let Some(profile) = self.deps.session.get_session().await? {
            if profile.banned {
                return Err(DomainError::new(ErrorKind::Banned, "launch.banned", false));
            }
        }

        let op_id = self.deps.registry.register("launch");
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut guard = self.inner.lock().await;
            guard.cancel_flag = Some(flag.clone());
            guard.current_sync_op = None;
        }
        self.set_snapshot(LaunchSnapshot {
            state: LaunchState::CheckingEnv,
            phase: "launch.checking_env".to_string(),
            progress: 0.0,
            operation_id: Some(op_id.clone()),
            pid: None,
            error: None,
            offline_stale: info.cache_age_ms
                > crate::modpack::manifest::MANIFEST_FRESH_TTL_MS as u64,
            warnings: conflict_warnings.clone(),
        })
        .await;

        self.deps.registry.set_warnings(&op_id, conflict_warnings.clone());
        let actor = self.clone();
        let op_for_task = op_id.clone();
        tokio::spawn(async move {
            actor.run_launch(op_for_task, req, flag).await;
        });
        Ok(op_id)
    }

    async fn fs_exists(&self, path: &std::path::Path) -> bool {
        self.deps.fs.exists(path).await
    }

    pub async fn cancel(&self, operation_id: &str) -> Result<()> {
        let (flag, sync_op, pid) = {
            let guard = self.inner.lock().await;
            if guard.snapshot.operation_id.as_deref() != Some(operation_id) {
                return Err(DomainError::new(
                    ErrorKind::NotFound,
                    "launch.operation_not_found",
                    false,
                ));
            }
            (
                guard.cancel_flag.clone(),
                guard.current_sync_op.clone(),
                guard.snapshot.pid,
            )
        };
        if let Some(flag) = &flag {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(sync_op) = &sync_op {
            let _ = self.deps.sync.cancel_sync(sync_op).await;
        }
        if let Some(pid) = pid {
            self.update_snapshot(|snap| {
                snap.state = LaunchState::Stopping;
                snap.phase = "launch.stopping".to_string();
            })
            .await;
            let _ = self.deps.runner.kill(pid).await;
        }
        Ok(())
    }

    async fn fail(
        &self,
        op_id: &str,
        err: DomainError,
        phase: &'static str,
    ) {
        self.deps.registry.set_phase(op_id, phase, 0.0);
        self.update_snapshot(|snap| {
            snap.state = LaunchState::Failed;
            snap.phase = phase.to_string();
            snap.error = Some(err.clone());
        })
        .await;
        self.deps
            .registry
            .finish(op_id, "failed", Some(err.with_operation(op_id.to_string())));
    }

    async fn finish_cancelled(&self, op_id: &str) {
        self.deps.registry.set_phase(op_id, "launch.cancelled", 0.0);
        let err = DomainError::new(ErrorKind::Cancelled, "launch.cancelled", false)
            .with_operation(op_id.to_string());
        self.update_snapshot(|snap| {
            snap.state = LaunchState::Cancelled;
            snap.phase = "launch.cancelled".to_string();
            snap.error = Some(err.clone());
        })
        .await;
        self.deps.registry.finish(op_id, "cancelled", Some(err));
    }

    /// Восстановление после рестарта ядра: живая игра — adopt + watcher,
    /// мёртвая/переиспользованная — pending-session в очередь (без токена тоже).
    pub async fn recover_on_start(&self, secret: &dyn crate::ports::secret::SecretStore) -> Result<()> {
        let Some(recovered) = self.deps.guard.recover_on_start().await? else {
            return Ok(());
        };
        let Some(key) = crate::modpack::executor::parse_instance_key_string(&recovered.instance_key)
        else {
            let _ = self.deps.guard.clear().await;
            return Ok(());
        };
        match self.deps.guard.check_alive().await {
            Ok(ProcessAlive::Alive(info)) => {
                let manifest = match self.deps.modpack.fetcher.state(&key).await {
                    Ok(Some(info)) => info.manifest,
                    _ => return Ok(()),
                };
                let flag = Arc::new(AtomicBool::new(false));
                {
                    let mut guard = self.inner.lock().await;
                    guard.cancel_flag = Some(flag.clone());
                    guard.current_sync_op = None;
                }
                self.set_snapshot(LaunchSnapshot {
                    state: LaunchState::Running,
                    phase: "launch.running".to_string(),
                    progress: 1.0,
                    operation_id: Some(recovered.session_id.clone()),
                    pid: Some(info.pid),
                    error: None,
                    offline_stale: false,
                    warnings: Vec::new(),
                })
                .await;
                let actor = self.clone();
                let instance_dir = self.deps.paths.instance_dir(&key);
                let op_id = recovered.session_id.clone();
                tokio::spawn(async move {
                    actor
                        .watch(
                            op_id,
                            info.pid,
                            instance_dir,
                            recovered.launched_at_ms,
                            flag,
                            key,
                            String::new(),
                            manifest,
                        )
                        .await;
                });
                Ok(())
            }
            _ => {
                if let Some(collector) = &self.deps.diagnostics {
                    let _ = crate::diagnostics::recover_session_to_pending(
                        recovered,
                        collector.queues(),
                        secret,
                    )
                    .await;
                }
                let _ = self.deps.guard.clear().await;
                Ok(())
            }
        }
    }

    async fn run_launch(&self, op_id: String, req: LaunchRequestDomain, flag: Arc<AtomicBool>) {
        let deps = &self.deps;
        let registry = &deps.registry;
        let mut weighted = WeightedProgress::new(&[5, 25, 35, 5, 30]);
        let cancelled = || flag.load(Ordering::SeqCst);

        // CheckingEnv: java + loader-совместимость (гейт уже был, перепроверка дёшева).
        Self::phase(registry, &op_id, "launch.checking_env", weighted.advance_to(0));
        let info = match self.load_manifest(&req).await {
            Ok(info) => info,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        let manifest = info.manifest.clone();
        let required_major = required_java_major(&manifest.mc_version);
        let java = match deps.java.resolve(required_major).await {
            Ok(java) => java,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        let installer = match loader_installer(&manifest.loader) {
            Ok(inst) => inst,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        if cancelled() {
            self.finish_cancelled(&op_id).await;
            return;
        }

        // Syncing.
        self.update_snapshot(|snap| {
            snap.state = LaunchState::Syncing;
            snap.phase = "launch.syncing".to_string();
        })
        .await;
        Self::phase(registry, &op_id, "launch.syncing", weighted.advance_to(1));
        let sync_op = match deps.sync.sync_now(req.instance_key.clone(), req.channel.clone()).await {
            Ok(op) => op,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        {
            let mut guard = self.inner.lock().await;
            guard.current_sync_op = Some(sync_op.clone());
        }
        loop {
            if cancelled() {
                let _ = deps.sync.cancel_sync(&sync_op).await;
                self.finish_cancelled(&op_id).await;
                return;
            }
            match registry.snapshot(&sync_op) {
                Some(snap) if snap.state == "succeeded" => break,
                Some(snap) if snap.state == "cancelled" => {
                    self.finish_cancelled(&op_id).await;
                    return;
                }
                Some(snap) if snap.state != "running" => {
                    let err = snap.error.clone().unwrap_or_else(|| {
                        DomainError::new(ErrorKind::Unspecified, "launch.sync_failed", false)
                    });
                    self.fail(&op_id, err, "launch.failed").await;
                    return;
                }
                _ => {}
            }
            deps.clock.sleep(std::time::Duration::from_millis(100)).await;
        }
        {
            let mut guard = self.inner.lock().await;
            guard.current_sync_op = None;
        }
        if cancelled() {
            self.finish_cancelled(&op_id).await;
            return;
        }

        // Перепроверка гейтов по фактическому состоянию после синка.
        let info2 = match self.load_manifest(&req).await {
            Ok(info) => info,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        let manifest = info2.manifest.clone();
        if let Ok(conflicts) = self.gate_conflicts(&req, &manifest).await {
            if !conflicts.is_empty() {
                let reasons: Vec<String> =
                    conflicts.into_iter().map(|(_, reason)| reason).collect();
                self.warn_conflicts(&reasons);
                registry.set_warnings(&op_id, reasons.clone());
                self.update_snapshot(|snap| {
                    snap.warnings = reasons;
                })
                .await;
            }
        }

        // PreparingRuntime.
        self.update_snapshot(|snap| {
            snap.state = LaunchState::PreparingRuntime;
            snap.phase = "launch.preparing_runtime".to_string();
        })
        .await;
        Self::phase(
            registry,
            &op_id,
            "launch.preparing_runtime",
            weighted.advance_to(2),
        );
        let instance_dir = deps.paths.instance_dir(&req.instance_key);
        let started_at_ms = deps.clock.now_ms();
        let prepared = async {
            let vjson = deps.catalog.version_json(&manifest.mc_version, &instance_dir).await?;
            let libraries_cp = deps.catalog.ensure_libraries(&vjson, &instance_dir).await?;
            deps.catalog.ensure_assets(&vjson, &instance_dir).await?;
            let natives_dir = instance_dir.join("natives");
            deps.catalog
                .extract_natives(&vjson, &instance_dir, &natives_dir)
                .await?;
            let loader_version = manifest
                .jvm_policy
                .as_ref()
                .and_then(|v| v.get("loader_version"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let loader_out = installer
                .install(&crate::loaders::LoaderInstallInput {
                    instance_dir: instance_dir.clone(),
                    mc_version: manifest.mc_version.clone(),
                    loader_version,
                    java: java.clone(),
                    downloader: deps.downloader.clone(),
                    fs: deps.fs.clone(),
                    runner: deps.runner.clone(),
                })
                .await?;
            Ok::<_, DomainError>((vjson, libraries_cp, loader_out, natives_dir))
        }
        .await;
        let (vjson, libraries_cp, loader_out, natives_dir) = match prepared {
            Ok(parts) => parts,
            Err(err) => {
                if cancelled() {
                    self.finish_cancelled(&op_id).await;
                } else {
                    self.fail(&op_id, err, "launch.failed").await;
                }
                return;
            }
        };
        let _ = vjson;
        if cancelled() {
            self.finish_cancelled(&op_id).await;
            return;
        }

        // StartingProcess.
        self.update_snapshot(|snap| {
            snap.state = LaunchState::StartingProcess;
            snap.phase = "launch.starting_process".to_string();
        })
        .await;
        Self::phase(
            registry,
            &op_id,
            "launch.starting_process",
            weighted.advance_to(3),
        );
        let profile = deps.session.get_session().await.ok().flatten();
        let Some(profile) = profile else {
            self.fail(
                &op_id,
                DomainError::new(ErrorKind::Unauthorized, "launch.no_session", false),
                "launch.failed",
            )
            .await;
            return;
        };
        let ygg_token = match deps.session.access_token("ygg").await {
            Ok(Some(token)) => token,
            _ => {
                self.fail(
                    &op_id,
                    DomainError::new(ErrorKind::Unauthorized, "launch.no_ygg_token", false),
                    "launch.failed",
                )
                .await;
                return;
            }
        };
        let settings = deps.settings.get().await.unwrap_or_default();
        let collector = GcCollector::from_setting(&settings.jvm_collector);
        let preset = JvmPreset::from_setting(&settings.jvm_preset);
        let server_policy: Option<JvmArgPolicy> = manifest
            .jvm_policy
            .as_ref()
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let merged_policy = merge_policy(server_policy.as_ref());
        let mut classpath = libraries_cp.clone();
        for entry in &loader_out.classpath {
            if !classpath.contains(entry) {
                classpath.push(entry.clone());
            }
        }
        let game_args: Vec<String> = vec![
            "--username".to_string(),
            profile.username.clone(),
            "--uuid".to_string(),
            profile.profile_id.clone(),
            "--accessToken".to_string(),
            ygg_token,
            "--version".to_string(),
            manifest.mc_version.clone(),
            "--gameDirectory".to_string(),
            instance_dir.to_string_lossy().into_owned(),
            "--assetsDir".to_string(),
            instance_dir.join("assets").to_string_lossy().into_owned(),
            "--assetIndex".to_string(),
            manifest.mc_version.clone(),
        ];
        let jvm_args = match build_jvm_args(&BuildArgsInput {
            major: java.major,
            collector,
            preset,
            custom_args: &settings.jvm_custom_args,
            policy: &merged_policy,
            classpath,
            natives_path: natives_dir,
            authlib_injector: None,
            main_class: loader_out.main_class.clone(),
            game_args: &game_args,
        }) {
            Ok(args) => args,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        let mut argv = vec![java.java_bin.to_string_lossy().into_owned()];
        argv.extend(jvm_args);
        let pid = match deps
            .runner
            .spawn(SpawnSpec { argv, env: Vec::new(), cwd: instance_dir.clone() })
            .await
        {
            Ok(pid) => pid,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        let proc_info = match deps.runner.probe(pid).await {
            Ok(Some(info)) => info,
            _ => {
                self.fail(
                    &op_id,
                    DomainError::new(ErrorKind::Unspecified, "launch.probe_failed", false),
                    "launch.failed",
                )
                .await;
                return;
            }
        };
        if let Err(err) = deps
            .guard
            .record_launch_with_instance(
                pid,
                proc_info.start_time,
                &proc_info.exe_path,
                &req.instance_key.to_string(),
                &op_id,
                started_at_ms,
            )
            .await
        {
            self.fail(&op_id, err, "launch.failed").await;
            return;
        }
        self.update_snapshot(|snap| {
            snap.state = LaunchState::Running;
            snap.phase = "launch.running".to_string();
            snap.pid = Some(pid);
            snap.progress = weighted.advance_to(4);
        })
        .await;
        Self::phase(registry, &op_id, "launch.running", 1.0);
        registry.finish(&op_id, "succeeded", None);

        // Watchdog.
        let actor = self.clone();
        let watch_key = req.instance_key.clone();
        let watch_java_version = java.version_string.clone();
        let watch_manifest = manifest.clone();
        tokio::spawn(async move {
            actor
                .watch(
                    op_id,
                    pid,
                    instance_dir,
                    started_at_ms,
                    flag,
                    watch_key,
                    watch_java_version,
                    watch_manifest,
                )
                .await;
        });
    }

    async fn read_log_tail(&self, instance_dir: &std::path::Path) -> Vec<String> {
        match self.deps.fs.read(&instance_dir.join("logs/latest.log")).await {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
                let start = lines.len().saturating_sub(200);
                lines[start..].to_vec()
            }
            Err(_) => Vec::new(),
        }
    }

    async fn freshest_crash_report(&self, instance_dir: &std::path::Path) -> Option<i64> {
        let names = self
            .deps
            .fs
            .read_dir(&instance_dir.join("crash-reports"))
            .await
            .ok()?;
        let mut best: Option<i64> = None;
        for name in names {
            if let Ok(Some(meta)) = self
                .deps
                .fs
                .metadata(&instance_dir.join("crash-reports").join(name))
                .await
            {
                best = Some(match best {
                    Some(current) => current.max(meta.mtime_ms),
                    None => meta.mtime_ms,
                });
            }
        }
        best
    }

    async fn build_crash_artifacts(
        &self,
        key: &InstanceKey,
        manifest: &crate::modpack::manifest::Manifest,
        java_version: &str,
        instance_dir: &std::path::Path,
    ) -> crate::diagnostics::bundle::CrashArtifacts {
        let latest_log_tail = self
            .deps
            .fs
            .read(&instance_dir.join("logs/latest.log"))
            .await
            .unwrap_or_default();
        let mut crash_reports = Vec::new();
        if let Ok(names) = self.deps.fs.read_dir(&instance_dir.join("crash-reports")).await {
            for name in names {
                crash_reports.push(instance_dir.join("crash-reports").join(name));
            }
        }
        let debug_log = {
            let candidate = instance_dir.join("logs/debug.log");
            if self.deps.fs.exists(&candidate).await {
                Some(candidate)
            } else {
                None
            }
        };
        let mut hs_err = Vec::new();
        if let Ok(names) = self.deps.fs.read_dir(instance_dir).await {
            for name in names {
                if name.starts_with("hs_err_pid") {
                    hs_err.push(instance_dir.join(name));
                }
            }
        }
        let choices = match self.deps.modpack.actor.get_choices(key, manifest).await {
            Ok(choices) => choices.enabled.into_iter().collect(),
            Err(_) => Vec::new(),
        };
        let manifest_cache_blake3 = match self.deps.fs.read(&self.deps.paths.manifest_cache(key)).await {
            Ok(bytes) => blake3::hash(&bytes).to_hex().to_string(),
            Err(_) => String::new(),
        };
        crate::diagnostics::bundle::CrashArtifacts {
            latest_log_tail,
            crash_reports,
            debug_log,
            hs_err,
            env: crate::diagnostics::bundle::BundleEnv {
                os: std::env::consts::OS.to_string(),
                java_version: java_version.to_string(),
                mc_version: manifest.mc_version.clone(),
                loader: manifest.loader.as_str().to_string(),
                mods: manifest.files.iter().map(|f| f.path.clone()).collect(),
                choices,
                manifest_cache_blake3,
                server_id: key.server_id.clone(),
                exit_code: None,
            },
        }
    }

    async fn watch(
        &self,
        op_id: String,
        pid: u32,
        instance_dir: PathBuf,
        started_at_ms: i64,
        flag: Arc<AtomicBool>,
        instance_key: InstanceKey,
        java_version: String,
        manifest: crate::modpack::manifest::Manifest,
    ) {
        loop {
            self.deps
                .clock
                .sleep(std::time::Duration::from_secs(2))
                .await;
            if flag.load(Ordering::SeqCst) {
                let _ = self.deps.runner.kill(pid).await;
                let _ = self.deps.guard.clear().await;
                self.update_snapshot(|snap| {
                    snap.state = LaunchState::Cancelled;
                    snap.phase = "launch.cancelled".to_string();
                    snap.pid = None;
                })
                .await;
                return;
            }
            let alive = self.deps.guard.check_alive().await.unwrap_or(ProcessAlive::UnknownPlatform);
            match alive {
                ProcessAlive::Alive(_) => {
                    let _ = self.deps.guard.heartbeat(&op_id).await;
                    continue;
                }
                ProcessAlive::UnknownPlatform => {
                    // Проба недоступна: полагаемся на try_wait ниже.
                }
                ProcessAlive::Dead | ProcessAlive::ReusedPid => {}
            }
            let exited = self.deps.runner.try_wait(pid).await.ok().flatten();
            let should_finish = exited.is_some() || matches!(alive, ProcessAlive::Dead | ProcessAlive::ReusedPid);
            if !should_finish {
                continue;
            }
            let log_tail = self.read_log_tail(&instance_dir).await;
            let fresh = self.freshest_crash_report(&instance_dir).await;
            let outcome = classify_exit(&ExitInput {
                exit_code: exited.as_ref().and_then(|s| s.code),
                signal: exited.as_ref().and_then(|s| s.signal),
                log_tail: log_tail.clone(),
                fresh_crash_report_mtime_ms: fresh,
                started_at_ms,
            });
            let _ = self.deps.guard.clear().await;
            match outcome {
                LaunchOutcome::Normal => {
                    if let Some(collector) = &self.deps.diagnostics {
                        let profile_id = self
                            .deps
                            .session
                            .get_session()
                            .await
                            .ok()
                            .flatten()
                            .map(|p| p.profile_id);
                        let ended_at_ms = self.deps.clock.now_ms();
                        let session = crate::diagnostics::queue::PendingSession {
                            session_id: op_id.clone(),
                            profile_id,
                            instance_key: instance_key.to_string(),
                            server_id: instance_key.server_id.clone(),
                            duration_s: ((ended_at_ms - started_at_ms) / 1000).max(0) as u64,
                            ended_at_ms,
                            attempts: 0,
                            state: crate::diagnostics::queue::PendingState::Queued,
                        };
                        if let Err(err) = collector.queues().enqueue_session(session).await {
                            tracing::warn!(code = %err.code, "pending-session не записан");
                        }
                    }
                    self.update_snapshot(|snap| {
                        snap.state = LaunchState::ExitedNormal;
                        snap.phase = "launch.exited".to_string();
                        snap.pid = None;
                    })
                    .await;
                }
                LaunchOutcome::Crashed { reason } => {
                    if let Some(collector) = &self.deps.diagnostics {
                        let artifacts = self
                            .build_crash_artifacts(&instance_key, &manifest, &java_version, &instance_dir)
                            .await;
                        let input = ExitInput {
                            exit_code: exited.as_ref().and_then(|s| s.code),
                            signal: exited.as_ref().and_then(|s| s.signal),
                            log_tail,
                            fresh_crash_report_mtime_ms: fresh,
                            started_at_ms,
                        };
                        if let Err(err) = collector
                            .maybe_collect(&op_id, &instance_key, &input, artifacts)
                            .await
                        {
                            tracing::warn!(code = %err.code, "crash collect не удался");
                        }
                    }
                    let mut err = DomainError::new(ErrorKind::Unspecified, "launch.crashed", false);
                    err.debug_ref = Some(reason);
                    self.update_snapshot(|snap| {
                        snap.state = LaunchState::Crashed;
                        snap.phase = "launch.crashed".to_string();
                        snap.error = Some(err);
                        snap.pid = None;
                    })
                    .await;
                }
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_major_mapping() {
        assert_eq!(required_java_major("1.20.4"), 17);
        assert_eq!(required_java_major("1.20.5"), 21);
        assert_eq!(required_java_major("1.21.1"), 21);
        assert_eq!(required_java_major("1.22"), 25);
        assert_eq!(required_java_major("1.16.5"), 17);
    }

    #[test]
    fn snapshot_default_is_idle() {
        let snap = LaunchSnapshot::default();
        assert_eq!(snap.state, LaunchState::Idle);
        assert!(!snap.state.is_active());
        assert!(LaunchState::Running.is_active());
    }

    #[test]
    fn _unused_types_linked() {
        let _ = std::collections::HashMap::<String, String>::new();
    }

    // ---- Гейты и happy-path на фейках (Step 7) ----

    use crate::auth::session::SessionActor;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::downloader::{DownloadPool, Downloader};
    use crate::java::catalog::JavaCatalogEntry;
    use crate::java::resolver::JavaResolver;
    use crate::java::JavaVendor;
    use crate::modpack::actor::{GameDirActor, SyncDeps};
    use crate::modpack::manifest::{
        FileSide, LoaderKindDomain, ManifestFetcher, ManifestFile, ManifestSource as FetchSource,
    };
    use crate::modpack::sha_index::ShaIndexStore;
    use crate::modpack::ModpackCore;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{
        FakeDnsResolver, FakeFileSystem, FakeHttpClient, FakeProcessRunner, InMemoryLocalStore,
        InMemorySecretStore,
    };
    use crate::ports::idgen::DeterministicIdGen;
    use crate::ports::secret::SecretStore as _;
    use sha1::{Digest as _, Sha1};
    use std::net::IpAddr;
    use std::path::PathBuf;

    fn sha1_hex(bytes: &[u8]) -> String {
        Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn launch_manifest(loader: LoaderKindDomain, files: Vec<ManifestFile>) -> crate::modpack::manifest::Manifest {
        crate::modpack::manifest::Manifest {
            server_id: "srv1".to_string(),
            channel: "stable".to_string(),
            build_key: "buildA".to_string(),
            build_name: "Pack".to_string(),
            mc_version: "1.21.1".to_string(),
            loader,
            files,
            profiles: Vec::new(),
            cdn_hosts: vec!["cdn.example".to_string()],
            external_mod_policy: crate::modpack::manifest::ExternalModPolicy::AuditOnly,
            jvm_policy: None,
        }
    }

    fn mod_file(mod_id: &str, path: &str, content: &[u8], optional: bool, enabled_by_default: bool) -> ManifestFile {
        ManifestFile {
            mod_id: mod_id.to_string(),
            path: path.to_string(),
            url: format!("https://cdn.example/{path}"),
            size: content.len() as u64,
            blake3: Some(blake3::hash(content).to_hex().to_string()),
            sha1: None,
            side: FileSide::Both,
            optional,
            enabled_by_default,
            platform_enabled_by_default: None,
            overwrite: true,
            conflicts_with: Vec::new(),
            dependencies: Vec::new(),
            profiles: Vec::new(),
        }
    }

    struct LaunchHarness {
        actor: LaunchActor,
        hub: Arc<crate::logs::LogHub>,
        runner: Arc<FakeProcessRunner>,
        fake: FakeHttpClient,
        fs: Arc<FakeFileSystem>,
        paths: DataPaths,
        clock: ManualClock,
        settings: crate::settings::SettingsActor,
    }

    async fn launch_harness(
        manifest: crate::modpack::manifest::Manifest,
        contents: &[(&str, &[u8])],
        banned: bool,
        seed_cached_manifest_age_ms: Option<i64>,
    ) -> LaunchHarness {
        let fake = FakeHttpClient::new();
        let hdr = vec![("content-type".to_string(), "application/json".to_string())];
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/manifest",
            200,
            hdr.clone(),
            vec![serde_json::to_vec(&manifest).unwrap()],
        );
        for (path, bytes) in contents {
            fake.add_route(
                "GET",
                &format!("https://cdn.example/{path}"),
                200,
                vec![],
                vec![bytes.to_vec()],
            );
        }
        // Mojang catalog routes.
        fake.add_route(
            "GET",
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
            200,
            hdr.clone(),
            vec![br#"{"versions":[{"id":"1.21.1","url":"https://piston-meta.mojang.com/v.json"}]}"#.to_vec()],
        );
        let lib_content = b"library-bytes";
        fake.add_route(
            "GET",
            "https://piston-meta.mojang.com/v.json",
            200,
            hdr.clone(),
            vec![format!(
                r#"{{"id":"1.21.1","mainClass":"net.minecraft.client.main.Main","assetIndex":{{"url":"https://piston-data.mojang.com/assets.json"}},"libraries":[{{"name":"org.example:liba:1.0","downloads":{{"artifact":{{"url":"https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar","sha1":"{}","size":{}}}}}}}]}}"#,
                sha1_hex(lib_content),
                lib_content.len()
            )
            .into_bytes()],
        );
        fake.add_route(
            "GET",
            "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar",
            200,
            vec![],
            vec![lib_content.to_vec()],
        );
        fake.add_route(
            "GET",
            "https://piston-data.mojang.com/assets.json",
            200,
            hdr.clone(),
            vec![br#"{"objects":{}}"#.to_vec()],
        );
        // Fabric loader jars + sha1 sidecars.
        for (url, content) in [
            (
                "https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar",
                b"fabric-loader-jar".as_slice(),
            ),
            (
                "https://maven.fabricmc.net/net/fabricmc/intermediary/1.21.1/intermediary-1.21.1.jar",
                b"intermediary-jar".as_slice(),
            ),
        ] {
            fake.add_route(
                "GET",
                &format!("{url}.sha1"),
                200,
                vec![],
                vec![sha1_hex(content).into_bytes()],
            );
            fake.add_route("GET", url, 200, vec![], vec![content.to_vec()]);
        }

        let fs = Arc::new(FakeFileSystem::new());
        let paths = DataPaths::new(PathBuf::from("data"));
        let key = InstanceKey {
            server_id: "srv1".to_string(),
            build_key: "buildA".to_string(),
            loader: manifest.loader.as_str().to_string(),
        };
        let clock = ManualClock::new(1_000_000_000);
        let clock_dyn: Arc<dyn Clock> = Arc::new(clock.clone());
        let registry = Arc::new(crate::operations::OperationRegistry::new(Arc::new(
            DeterministicIdGen::new(31),
        )));
        let resolver = FakeDnsResolver::new();
        for host in [
            "cdn.example",
            "piston-meta.mojang.com",
            "libraries.minecraft.net",
            "piston-data.mojang.com",
            "maven.fabricmc.net",
            "maven.neoforged.net",
            "api.adoptium.net",
        ] {
            resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
        }
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy {
                allowed_hosts: vec![
                    "127.0.0.1".to_string(),
                    "cdn.example".to_string(),
                    "piston-meta.mojang.com".to_string(),
                    "libraries.minecraft.net".to_string(),
                    "piston-data.mojang.com".to_string(),
                    "maven.fabricmc.net".to_string(),
                    "maven.neoforged.net".to_string(),
                    "api.adoptium.net".to_string(),
                ],
                allow_private_dev: true,
            },
            Arc::new(resolver),
        ));
        let journal_store: Arc<dyn crate::ports::local_store::LocalStore> =
            Arc::new(InMemoryLocalStore::new());
        let sha = Arc::new(ShaIndexStore::new(journal_store.clone()));
        let pool = Arc::new(DownloadPool::new(4));
        let downloader = Arc::new(Downloader::new(
            backend.clone(),
            fs.clone(),
            clock_dyn.clone(),
            Arc::new(DeterministicIdGen::new(32)),
            pool.clone(),
        ));
        let secret = Arc::new(InMemorySecretStore::default());
        let hub = Arc::new(crate::logs::LogHub::new(
            clock_dyn.clone(),
            fs.clone(),
            PathBuf::from("logs/core.log"),
        ));
        let session = SessionActor::spawn_with_store(
            secret.clone(),
            crate::auth::api::AuthApi::new(backend.clone()),
            fs.clone(),
            paths.clone(),
            clock_dyn.clone(),
            registry.clone(),
            Arc::new(InMemoryLocalStore::new()),
            Arc::new(DeterministicIdGen::new(33)),
            Some(hub.clone()),
        );
        let fetcher = Arc::new(ManifestFetcher::new(
            backend.clone(),
            fs.clone(),
            paths.clone(),
            clock_dyn.clone(),
            "http://127.0.0.1:8080".to_string(),
            Arc::new(session.clone()),
            crate::modpack::manifest::ManifestApiMode::New,
        ));
        let settings = crate::settings::SettingsActor::spawn(fs.clone(), paths.settings());
        let modpack_actor = GameDirActor::spawn_with_sync(
            fs.clone(),
            paths.clone(),
            SyncDeps {
                fetcher: fetcher.clone(),
                backend: backend.clone(),
                sha_index: sha.clone(),
                pool: pool.clone(),
                clock: clock_dyn.clone(),
                idgen: Arc::new(DeterministicIdGen::new(34)),
                registry: registry.clone(),
                logs: None,
                settings: Some(settings.clone()),
                journal_store: journal_store.clone(),
            },
        );
        let runner = Arc::new(FakeProcessRunner::new());
        runner.script_output("bin/java", "openjdk 21.0.3 Temurin");
        let java_resolver = Arc::new(JavaResolver::with_catalog_entries(
            fs.clone(),
            downloader.clone(),
            paths.clone(),
            runner.clone(),
            vec![JavaCatalogEntry {
                vendor: JavaVendor::Temurin,
                major: 21,
                download_url: "https://api.adoptium.net/fake21".to_string(),
                sha256: String::new(),
                known_bad_versions: Vec::new(),
            }],
            Vec::new(),
        ));
        let catalog = Arc::new(crate::minecraft::catalog::MinecraftCatalog::new(
            backend.clone(),
            downloader.clone(),
            fs.clone(),
        ));
        let guard = Arc::new(crate::minecraft::process_guard::ProcessGuard::with_paths(
            Arc::new(InMemoryLocalStore::new()),
            fs.clone(),
            runner.clone(),
            clock_dyn.clone(),
            paths.clone(),
        ));
        let launch_actor = LaunchActor::spawn(LaunchDeps {
            sync: Arc::new(GameDirSyncPort { actor: modpack_actor.clone() }),
            java: java_resolver,
            catalog,
            downloader,
            runner: runner.clone(),
            guard,
            settings: settings.clone(),
            registry: registry.clone(),
            clock: clock_dyn.clone(),
            session: session.clone(),
            modpack: Arc::new(ModpackCore { actor: modpack_actor, fetcher: fetcher.clone() }),
            fs: fs.clone(),
            paths: paths.clone(),
            logs: Some(hub.clone()),
            diagnostics: None,
        });

        // Сид сессии (токен ygg + профиль) напрямую в стор и кэш — без логина.
        {
            secret
                .set(
                    "session:current",
                    r#"{"profile_id":"u1","generation":1}"#,
                )
                .await
                .unwrap();
            secret.set("session:u1:access:ygg", "YGG-TOKEN").await.unwrap();
            secret.set("session:u1:access:launcher", "YGG-TOKEN").await.unwrap();
            secret.set("session:u1:refresh:device", "REFRESH").await.unwrap();
            let cache = serde_json::json!({
                "profile_id": "u1", "generation": 1,
                "profile": {"profile_id": "u1", "username": "Steve", "banned": banned},
                "access_expires_at_ms": {"ygg": 9999999999999i64, "launcher": 9999999999999i64},
            });
            fs.write_atomic(
                &paths.profile_cache(),
                &serde_json::to_vec(&cache).unwrap(),
                0o600,
            )
            .await
            .unwrap();
            if let Some(age_ms) = seed_cached_manifest_age_ms {
                let cache_entry = crate::modpack::manifest::ManifestCache {
                    fetched_at_ms: clock.now_ms() - age_ms,
                    etag: None,
                    server_id: "srv1".to_string(),
                    manifest: manifest.clone(),
                };
                fs.write_atomic(
                    &paths.manifest_cache(&key),
                    &serde_json::to_vec(&cache_entry).unwrap(),
                    0o600,
                )
                .await
                .unwrap();
            }
        }

        // Установленная managed-Java 21 (seed до resolve).
        let java_bin = paths.java_runtime_dir("temurin", 21).join("bin/java");
        fs.seed_file(&java_bin, b"java".to_vec());

        LaunchHarness { actor: launch_actor, hub, runner, fake, fs, paths, clock, settings }
    }

    fn launch_key(loader: &str) -> InstanceKey {
        InstanceKey {
            server_id: "srv1".to_string(),
            build_key: "buildA".to_string(),
            loader: loader.to_string(),
        }
    }

    async fn wait_state(actor: &LaunchActor, want: LaunchState) -> LaunchSnapshot {
        for _ in 0..600 {
            let snap = actor.state().await;
            if snap.state == want {
                return snap;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("состояние не стало {want:?}, последнее: {:?}", actor.state().await)
    }

    fn happy_manifest() -> crate::modpack::manifest::Manifest {
        launch_manifest(
            LoaderKindDomain::Fabric,
            vec![
                mod_file("moda", "mods/a.jar", b"content-a", false, true),
                mod_file("optmod", "mods/opt.jar", b"content-opt", true, false),
            ],
        )
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn launch_happy_path_running_then_normal_exit() {
        let manifest = happy_manifest();
        let contents: [(&str, &[u8]); 2] = [("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")];
        let h = launch_harness(manifest, &contents, false, None).await;
        let op = h
            .actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("fabric"),
                channel: "stable".to_string(),
            })
            .await
            .unwrap();
        assert!(!op.is_empty());
        let snap = wait_state(&h.actor, LaunchState::Running).await;
        let pid = snap.pid.expect("pid запущен");
        let spawns = h.runner.spawn_log();
        assert_eq!(spawns.len(), 1);
        let argv = &spawns[0].argv;
        assert!(argv.iter().any(|a| a == "--accessToken"), "токен только в argv: {argv:?}");
        assert!(argv.iter().any(|a| a == "YGG-TOKEN"));
        // Preload выключен по умолчанию: opt.jar не должен скачиваться.
        let base = h.paths.instance_dir(&launch_key("fabric"));
        assert!(!h.fs.exists(&base.join("mods/opt.jar.dis")).await);
        assert!(!h.fs.exists(&base.join("mods/opt.jar")).await);

        h.runner
            .complete(pid, crate::ports::process::ExitStatus { code: Some(0), signal: None });
        let exited = wait_state(&h.actor, LaunchState::ExitedNormal).await;
        assert_eq!(exited.pid, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn launch_gates_block_before_downloads() {
        // Конфликт включённых.
        let mut a = mod_file("alpha", "mods/a.jar", b"content-a", false, true);
        a.conflicts_with = vec!["beta".to_string()];
        let b = mod_file("beta", "mods/b.jar", b"content-b", false, true);
        let manifest = launch_manifest(LoaderKindDomain::Fabric, vec![a, b]);
        let contents: [(&str, &[u8]); 2] = [("mods/a.jar", b"content-a"), ("mods/b.jar", b"content-b")];
        let h = launch_harness(manifest, &contents, false, None).await;
        // Конфликт — предупреждение, не отказ: запуск продолжается до Running,
        // причины лежат в snapshot.warnings и в логе.
        let _op = h
            .actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("fabric"),
                channel: "stable".to_string(),
            })
            .await
            .expect("launch с конфликтом обязан продолжаться");
        let snap = wait_state(&h.actor, LaunchState::Running).await;
        assert!(
            snap.warnings.iter().any(|w| w.contains("alpha") && w.contains("beta")),
            "warnings должны именовать обоих участников: {:?}",
            snap.warnings
        );
        assert!(
            h.fake.requests().iter().any(|r| r.url.contains("cdn.example")),
            "файлы обязаны скачиваться несмотря на предупреждение"
        );
        let log_filter = crate::logs::LogFilter::default().compile().unwrap();
        let hub_text: String = h
            .hub
            .snapshot(&log_filter, 0)
            .iter()
            .map(|r| r.message.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            hub_text.contains("alpha") && hub_text.contains("beta") && hub_text.contains("warning"),
            "предупреждение обязано быть в LogHub: {hub_text}"
        );
        let pid = snap.pid.expect("pid игры");
        h.runner.complete(
            pid,
            crate::ports::process::ExitStatus { code: Some(0), signal: None },
        );
        let _ = wait_state(&h.actor, LaunchState::ExitedNormal).await;

        // Забаненный профиль.
        let h = launch_harness(happy_manifest(), &[("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")], true, None).await;
        let err = h
            .actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("fabric"),
                channel: "stable".to_string(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Banned);
        assert_eq!(err.code, "launch.banned");

        // External-blocked маркер.
        let h = launch_harness(happy_manifest(), &[("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")], false, None).await;
        let base = h.paths.instance_dir(&launch_key("fabric"));
        h.fs.seed_file(base.join("external-blocked.json"), b"{\"blocked\":[\"mods/x.jar\"]}".to_vec());
        let err = h
            .actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("fabric"),
                channel: "stable".to_string(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, "launch.external_blocked");

        // Неподдерживаемый загрузчик.
        let quilt = launch_manifest(
            LoaderKindDomain::Other("quilt".to_string()),
            vec![mod_file("moda", "mods/a.jar", b"content-a", false, true)],
        );
        let h = launch_harness(quilt, &[("mods/a.jar", b"content-a")], false, None).await;
        let err = h
            .actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("quilt"),
                channel: "stable".to_string(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::UnsupportedLoader);
        assert_eq!(
            h.fake.requests().iter().filter(|r| r.url.contains("cdn.example")).count(),
            0
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn launch_voxy_distant_horizons_warns_but_runs() {
        let mut voxy = mod_file("voxy", "mods/voxy.jar", b"voxy-bytes", false, true);
        voxy.conflicts_with = vec!["distant_horizons".to_string()];
        let dh = mod_file("distant_horizons", "mods/distant_horizons.jar", b"dh-bytes", false, true);
        let manifest = launch_manifest(LoaderKindDomain::Fabric, vec![voxy, dh]);
        let contents: [(&str, &[u8]); 2] = [
            ("mods/voxy.jar", b"voxy-bytes"),
            ("mods/distant_horizons.jar", b"dh-bytes"),
        ];
        let h = launch_harness(manifest, &contents, false, None).await;
        h.actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("fabric"),
                channel: "stable".to_string(),
            })
            .await
            .expect("Voxy + Distant Horizons обязаны запускаться с предупреждением");
        let snap = wait_state(&h.actor, LaunchState::Running).await;
        assert_eq!(snap.state, LaunchState::Running);
        assert!(
            snap.warnings
                .iter()
                .any(|w| w.contains("voxy") && w.contains("distant_horizons")),
            "warning с именами обоих модов: {:?}",
            snap.warnings
        );
        let pid = snap.pid.expect("pid");
        h.runner.complete(
            pid,
            crate::ports::process::ExitStatus { code: Some(0), signal: None },
        );
        let _ = wait_state(&h.actor, LaunchState::ExitedNormal).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn launch_offline_stale_over_7_days_rejected() {
        let eight_days_ms = 8 * 24 * 3600 * 1000i64;
        let h = launch_harness(
            happy_manifest(),
            &[("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")],
            false,
            Some(eight_days_ms),
        )
        .await;
        let err = h
            .actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("fabric"),
                channel: "stable".to_string(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::OfflineStaleCache);
        assert_eq!(err.code, "launch.offline_cache_expired");
        let _ = FetchSource::Cached;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn second_launch_while_running_is_busy_and_preload_works() {
        let contents: [(&str, &[u8]); 2] = [("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")];
        let h = launch_harness(happy_manifest(), &contents, false, None).await;
        h.settings
            .patch(crate::settings::SettingsPatchDomain {
                preload_disabled_mods: Some(true),
                ..Default::default()
            })
            .await
            .unwrap();
        let _op = h
            .actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("fabric"),
                channel: "stable".to_string(),
            })
            .await
            .unwrap();
        let snap = wait_state(&h.actor, LaunchState::Running).await;
        let pid = snap.pid.unwrap();

        let err = h
            .actor
            .launch(LaunchRequestDomain {
                instance_key: launch_key("fabric"),
                channel: "stable".to_string(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Busy);

        // Preload докачал отключённый optional в .dis.
        let base = h.paths.instance_dir(&launch_key("fabric"));
        for _ in 0..200 {
            if h.fs.exists(&base.join("mods/opt.jar.dis")).await {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(h.fs.file_bytes(&base.join("mods/opt.jar.dis")).unwrap(), b"content-opt");

        h.runner
            .complete(pid, crate::ports::process::ExitStatus { code: Some(0), signal: None });
        let _ = wait_state(&h.actor, LaunchState::ExitedNormal).await;
    }
}
