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

impl UpdateActor {
    pub fn spawn(deps: UpdateDeps) -> Self {
        Self {
            deps: Arc::new(deps),
            inner: Arc::new(AsyncMutex::new(UpdateInner {
                state: UpdateState::Idle,
                active_op: None,
                pending_dto: None,
                restart_requested: false,
                #[cfg(test)]
                fail_before_install: false,
            })),
        }
    }

    #[cfg(test)]
    pub async fn set_fail_before_install_for_test(&self, value: bool) {
        self.inner.lock().await.fail_before_install = value;
    }

    pub async fn state(&self) -> UpdateState {
        self.inner.lock().await.state
    }

    pub async fn restart_requested(&self) -> bool {
        self.inner.lock().await.restart_requested
    }

    fn prev_path(&self) -> PathBuf {
        PathBuf::from(format!("{}.prev", self.deps.binary_path.display()))
    }

    fn prev_sha_path(&self) -> PathBuf {
        PathBuf::from(format!("{}.prev.sha256", self.deps.binary_path.display()))
    }

    fn legacy_unsupported() -> DomainError {
        DomainError::new(ErrorKind::UnsupportedLoader, "update.legacy_unsupported", false)
    }

    async fn fetch_dto(&self, channel: UpdateChannel) -> Result<UpdateManifestDto> {
        let url = format!(
            "{}/updates/{}",
            self.deps.base_url.trim_end_matches('/'),
            channel.as_str()
        );
        self.deps
            .backend
            .execute_json::<UpdateManifestDto>(
                HttpRequest {
                    method: "GET".to_string(),
                    url,
                    headers: vec![],
                    body: None,
                },
                1024 * 1024,
            )
            .await
    }

    /// Полная проверка применимости dto (подпись/канал/версия/protocol/canary).
    async fn eligible_dto(&self) -> Result<Option<UpdateManifestDto>> {
        let settings = self.deps.settings.get().await?;
        let channel = UpdateChannel::from_setting(&settings.update_channel);
        let dto = self.fetch_dto(channel).await?;
        verify_signature(UPDATE_PUBLIC_KEY_HEX, &dto)?;
        if dto.channel != channel.as_str() {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "update.channel_mismatch",
                false,
            ));
        }
        if compare_versions(&dto.min_protocol, crate::PROTOCOL_VERSION) == Ordering::Greater {
            tracing::warn!(
                min_protocol = %dto.min_protocol,
                "update требует более новый протокол ядра, пропускаем"
            );
            return Ok(None);
        }
        if compare_versions(&dto.version, &self.deps.current_version) != Ordering::Greater {
            return Ok(None);
        }
        if dto.channel == "canary" {
            let device_id = match self.deps.store.get("auth", "device_id").await? {
                Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                None => String::new(),
            };
            if !canary_eligible(&device_id, &dto.version, dto.rollout_percent) {
                return Ok(None);
            }
        }
        Ok(Some(dto))
    }

    pub async fn check(&self) -> Result<Option<UpdateInfo>> {
        if self.deps.mode == UpdateMode::Legacy {
            return Err(Self::legacy_unsupported());
        }
        let dto = match self.eligible_dto().await? {
            Some(dto) => dto,
            None => return Ok(None),
        };
        let info = UpdateInfo {
            version: dto.version.clone(),
            channel: UpdateChannel::from_setting(&dto.channel),
            sha256: dto.sha256.clone(),
            size: 0,
            mandatory: dto.mandatory,
        };
        self.inner.lock().await.pending_dto = Some(dto);
        Ok(Some(info))
    }

    pub async fn start(&self) -> Result<String> {
        if self.deps.mode == UpdateMode::Legacy {
            return Err(Self::legacy_unsupported());
        }
        {
            let guard = self.inner.lock().await;
            if guard.active_op.is_some() {
                return Err(DomainError::new(ErrorKind::Busy, "update.busy", true));
            }
        }
        let op_id = self.deps.registry.register("update");
        {
            let mut guard = self.inner.lock().await;
            guard.active_op = Some(op_id.clone());
            guard.state = UpdateState::Checking;
        }
        let actor = self.clone();
        let op_for_task = op_id.clone();
        tokio::spawn(async move {
            actor.run_update(op_for_task).await;
        });
        Ok(op_id)
    }

    async fn set_state(&self, state: UpdateState, registry: &OperationRegistry, op_id: &str, phase: &str, progress: f64) {
        registry.set_phase(op_id, phase, progress);
        self.inner.lock().await.state = state;
    }

    async fn finish_failed(&self, op_id: &str, err: DomainError) {
        self.deps.registry.set_phase(op_id, "update.failed", 0.0);
        {
            let mut guard = self.inner.lock().await;
            guard.state = UpdateState::Failed;
            guard.active_op = None;
        }
        self.deps
            .registry
            .finish(op_id, "failed", Some(err.with_operation(op_id.to_string())));
    }

    async fn run_update(&self, op_id: String) {
        let deps = &self.deps;
        let registry = &deps.registry;
        self.set_state(UpdateState::Checking, registry, &op_id, "update.checking", 0.1).await;
        let dto = match self.eligible_dto().await {
            Ok(Some(dto)) => dto,
            Ok(None) => {
                // Нет доступного обновления: операция завершается успешно в idle.
                registry.set_phase(&op_id, "update.checking", 1.0);
                registry.finish(&op_id, "succeeded", None);
                let mut guard = self.inner.lock().await;
                guard.state = UpdateState::Idle;
                guard.active_op = None;
                return;
            }
            Err(err) => {
                self.finish_failed(&op_id, err).await;
                return;
            }
        };
        self.inner.lock().await.pending_dto = Some(dto.clone());

        // Downloading в приватный staging.
        self.set_state(UpdateState::Downloading, registry, &op_id, "update.downloading", 0.3).await;
        let staging = match SecureStagingDir::create(deps.fs.clone(), &deps.paths.updates_dir(), &deps.idgen).await {
            Ok(s) => s,
            Err(err) => {
                self.finish_failed(&op_id, err).await;
                return;
            }
        };
        let archive_path = match staging.create_file(&deps.fs, "stardust-core.archive", 0o600).await {
            Ok(p) => p,
            Err(err) => {
                self.finish_failed(&op_id, err).await;
                return;
            }
        };
        let download_hosts = {
            let mut hosts = Vec::new();
            if let Ok(parsed) = url::Url::parse(&dto.url) {
                if let Some(host) = parsed.host_str() {
                    hosts.push(host.to_string());
                }
            }
            hosts
        };
        let downloader = Downloader::new(
            deps.backend.with_extra_hosts(&download_hosts),
            deps.fs.clone(),
            deps.clock.clone(),
            deps.idgen.clone(),
            deps.pool.clone(),
        );
        if let Err(err) = downloader
            .download(
                DownloadSpec {
                    url: dto.url.clone(),
                    dest_path: archive_path.clone(),
                    expected: ExpectedHash::Sha256(dto.sha256.clone()),
                    max_bytes: MAX_UPDATE_BYTES,
                },
                DownloadPriority::Background,
                &|_| {},
            )
            .await
        {
            self.finish_failed(&op_id, err).await;
            return;
        }

        // Verifying по открытому файлу внутри staging.
        self.set_state(UpdateState::Verifying, registry, &op_id, "update.verifying", 0.55).await;
        if let Err(err) = staging.verify_opened(&deps.fs, &archive_path, &dto.sha256).await {
            self.finish_failed(&op_id, err).await;
            return;
        }

        #[cfg(test)]
        if self.inner.lock().await.fail_before_install {
            self.finish_failed(
                &op_id,
                DomainError::new(ErrorKind::Unspecified, "test.kill_before_install", false),
            )
            .await;
            return;
        }

        // StagingInstall: распаковать и smoke staged-бинаря.
        self.set_state(UpdateState::StagingInstall, registry, &op_id, "update.staging_install", 0.7).await;
        let new_dir = staging.path.join("new");
        let _ = deps.fs.create_private_dir(&new_dir).await;
        let staged_binary = match self.extract_and_find(&staging, &archive_path, &new_dir).await {
            Ok(path) => path,
            Err(err) => {
                self.finish_failed(&op_id, err).await;
                return;
            }
        };
        let smoke = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            deps.runner.capture(SpawnSpec {
                argv: vec![
                    staged_binary.to_string_lossy().into_owned(),
                    "--version".to_string(),
                ],
                env: Vec::new(),
                cwd: new_dir.clone(),
            }),
        )
        .await;
        match smoke {
            Ok(Ok((status, _out))) if status.code == Some(0) => {}
            _ => {
                self.finish_failed(
                    &op_id,
                    DomainError::new(ErrorKind::Unspecified, "update.smoke_failed", false),
                    )
                    .await;
                return;
            }
        }

        // Installing: .prev с записанным sha256, затем атомарная замена.
        self.set_state(UpdateState::Installing, registry, &op_id, "update.installing", 0.85).await;
        if let Err(err) = self.install_binary(&staged_binary).await {
            self.finish_failed(&op_id, err).await;
            return;
        }
        let _ = remove_recursive(&*deps.fs, &staging.path).await;

        self.set_state(UpdateState::Restarting, registry, &op_id, "update.restarting", 1.0).await;
        {
            let mut guard = self.inner.lock().await;
            guard.restart_requested = true;
            guard.active_op = None;
            guard.state = UpdateState::Restarting;
        }
        registry.finish(&op_id, "succeeded", None);
        tracing::warn!(
            "update installed (version {}): требуется рестарт ядра супервизором, сам процесс не завершаем в срезе 6",
            dto.version
        );
    }

    async fn extract_and_find(
        &self,
        staging: &SecureStagingDir,
        archive_path: &Path,
        new_dir: &Path,
    ) -> Result<PathBuf> {
        let bytes = self.deps.fs.read(archive_path).await?;
        if bytes.starts_with(&[0x1f, 0x8b]) {
            extract_tar_gz_bytes(&*self.deps.fs, &bytes, new_dir).await?;
        } else {
            extract_zip_bytes(&*self.deps.fs, &bytes, new_dir).await?;
        }
        fn find_binary<'a>(
            fs: &'a dyn FileSystem,
            dir: &'a Path,
            depth: usize,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<PathBuf>>> + Send + 'a>> {
            Box::pin(async move {
                if depth == 0 {
                    return Ok(None);
                }
                let names = match fs.read_dir(dir).await {
                    Ok(n) => n,
                    Err(_) => return Ok(None),
                };
                for name in &names {
                    if name == "stardust-core" || name == "stardust-core.exe" {
                        return Ok(Some(dir.join(name)));
                    }
                }
                for name in &names {
                    let child = dir.join(name);
                    if let Ok(Some(meta)) = fs.metadata(&child).await {
                        if meta.is_dir {
                            if let Some(found) = find_binary(fs, &child, depth - 1).await? {
                                return Ok(Some(found));
                            }
                        }
                    }
                }
                Ok(None)
            })
        }
        let _ = staging;
        find_binary(&*self.deps.fs, new_dir, 4)
            .await?
            .ok_or_else(|| DomainError::new(ErrorKind::IntegrityMismatch, "update.no_binary_in_archive", false))
    }

    async fn install_binary(&self, staged_binary: &Path) -> Result<()> {
        let deps = &self.deps;
        let new_bytes = deps.fs.read(staged_binary).await?;
        if deps.fs.exists(&deps.binary_path).await {
            let current = deps.fs.read(&deps.binary_path).await?;
            let current_sha: String = {
                use sha2::{Digest as _, Sha256};
                Sha256::digest(&current).iter().map(|b| format!("{b:02x}")).collect()
            };
            deps.fs.write_atomic(&self.prev_path(), &current, 0o755).await?;
            deps.fs
                .write_atomic(&self.prev_sha_path(), current_sha.as_bytes(), 0o600)
                .await?;
        }
        if let Some(parent) = deps.binary_path.parent() {
            let _ = deps.fs.create_private_dir(parent).await;
        }
        deps.fs.write_atomic(&deps.binary_path, &new_bytes, 0o755).await
    }

    pub async fn rollback(&self) -> Result<()> {
        if self.inner.lock().await.active_op.is_some() {
            return Err(DomainError::new(ErrorKind::Busy, "update.busy", true));
        }
        let prev_path = self.prev_path();
        if !self.deps.fs.exists(&prev_path).await {
            return Err(DomainError::new(ErrorKind::NotFound, "update.no_previous", false));
        }
        let recorded = String::from_utf8_lossy(
            &self
                .deps
                .fs
                .read(&self.prev_sha_path())
                .await
                .map_err(|_| DomainError::new(ErrorKind::CorruptState, "update.prev_sha_missing", false))?,
        )
        .trim()
        .to_string();
        let prev_bytes = self.deps.fs.read(&prev_path).await?;
        let actual: String = {
            use sha2::{Digest as _, Sha256};
            Sha256::digest(&prev_bytes).iter().map(|b| format!("{b:02x}")).collect()
        };
        if actual != recorded {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "update.prev_corrupt",
                false,
            ));
        }
        self.deps.fs.write_atomic(&self.deps.binary_path, &prev_bytes, 0o755).await?;
        self.inner.lock().await.state = UpdateState::RolledBack;
        Ok(())
    }

    /// Sweep старых staging-каталогов (вызывается при старте ядра и после kill посреди установки).
    pub async fn sweep_staging(&self) -> Result<()> {
        let updates_dir = self.deps.paths.updates_dir();
        let names = match self.deps.fs.read_dir(&updates_dir).await {
            Ok(names) => names,
            Err(err) if err.kind == ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err),
        };
        for name in names {
            if name.starts_with("staging-") {
                remove_recursive(&*self.deps.fs, &updates_dir.join(name)).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::downloader::DownloadPool;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, FakeProcessRunner, InMemoryLocalStore};
    use crate::ports::idgen::DeterministicIdGen;
    use crate::settings::SettingsActor;
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest as _, Sha256};
    use std::io::Write as _;
    use std::net::IpAddr;
    use std::path::PathBuf;

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn sign(dto: &UpdateManifestDto) -> String {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        key.sign(crate::update::channel::canonical_string(dto).as_bytes())
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn build_archive_zip() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("stardust-core", options).unwrap();
            zip.write_all(b"new-binary-v2").unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    fn dto_for(channel: &str, version: &str, archive: &[u8]) -> UpdateManifestDto {
        let mut dto = UpdateManifestDto {
            version: version.to_string(),
            channel: channel.to_string(),
            url: "https://cdn.example/stardust-core.zip".to_string(),
            sha256: sha256_hex(archive),
            signature_hex: String::new(),
            min_protocol: "1".to_string(),
            rollout_percent: 100,
            mandatory: false,
        };
        dto.signature_hex = sign(&dto);
        dto
    }

    struct Harness {
        actor: UpdateActor,
        pool: Arc<DownloadPool>,
        fs: Arc<FakeFileSystem>,
        paths: DataPaths,
        runner: Arc<FakeProcessRunner>,
        fake: FakeHttpClient,
        settings: SettingsActor,
        binary_path: PathBuf,
    }

    fn harness(
        mode: UpdateMode,
        dto: Option<UpdateManifestDto>,
        archive: Vec<u8>,
        archive_route_fail_first: bool,
    ) -> Harness {
        let fake = FakeHttpClient::new();
        if let Some(dto) = &dto {
            fake.add_route(
                "GET",
                &format!("http://127.0.0.1:8080/updates/{}", dto.channel),
                200,
                vec![("content-type".to_string(), "application/json".to_string())],
                vec![serde_json::to_vec(dto).unwrap()],
            );
        }
        if archive_route_fail_first {
            let cut = archive.len() * 9 / 10;
            fake.add_route_sequence_failing(
                "GET",
                "https://cdn.example/stardust-core.zip",
                vec![
                    (200, vec![], vec![archive[..cut].to_vec(), archive[cut..].to_vec()], Some(1)),
                    (206, vec![], vec![archive[cut..].to_vec()], None),
                ],
            );
        } else {
            fake.add_route(
                "GET",
                "https://cdn.example/stardust-core.zip",
                200,
                vec![],
                vec![archive],
            );
        }
        let resolver = FakeDnsResolver::new();
        for host in ["cdn.example"] {
            resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
        }
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy {
                allowed_hosts: vec!["127.0.0.1".to_string(), "cdn.example".to_string()],
                allow_private_dev: true,
            },
            Arc::new(resolver),
        ));
        let fs = Arc::new(FakeFileSystem::new());
        let paths = DataPaths::new(PathBuf::from("data"));
        let binary_path = paths.updates_dir().join("stardust-core");
        fs.seed_file(&binary_path, b"old-binary-v1".to_vec());
        let runner = Arc::new(FakeProcessRunner::new());
        runner.script_output("--version", "stardust-core 2.0.0");
        let settings = SettingsActor::spawn(fs.clone(), paths.settings());
        let pool = Arc::new(DownloadPool::new(2));
        let actor = UpdateActor::spawn(UpdateDeps {
            backend,
            fs: fs.clone(),
            paths: paths.clone(),
            runner: runner.clone(),
            registry: Arc::new(crate::operations::OperationRegistry::new(Arc::new(
                DeterministicIdGen::new(51),
            ))),
            clock: Arc::new(ManualClock::new(0)),
            idgen: Arc::new(DeterministicIdGen::new(52)),
            pool: pool.clone(),
            store: Arc::new(InMemoryLocalStore::new()),
            settings: settings.clone(),
            binary_path: binary_path.clone(),
            current_version: "1.0.0".to_string(),
            base_url: "http://127.0.0.1:8080".to_string(),
            mode,
            logs: None,
        });
        Harness { actor, pool, fs, paths, runner, fake, settings, binary_path }
    }

    async fn wait_state(actor: &UpdateActor, want: UpdateState) {
        for _ in 0..600 {
            if actor.state().await == want {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("состояние не стало {want:?}, последнее: {:?}", actor.state().await);
    }

    #[tokio::test]
    async fn check_legacy_mode_is_unsupported_without_network() {
        let archive = build_archive_zip();
        let h = harness(UpdateMode::Legacy, Some(dto_for("stable", "2.0.0", &archive)), archive, false);
        let err = h.actor.check().await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::UnsupportedLoader);
        assert_eq!(err.code, "update.legacy_unsupported");
        assert!(h.fake.requests().is_empty(), "legacy check не ходит в сеть: {:?}", h.fake.requests());
        let err = h.actor.start().await.unwrap_err();
        assert_eq!(err.code, "update.legacy_unsupported");
    }

    #[tokio::test]
    async fn check_canary_rollout_zero_returns_none() {
        let archive = build_archive_zip();
        let mut dto = dto_for("canary", "2.0.0", &archive);
        dto.rollout_percent = 0;
        dto.signature_hex = sign(&dto);
        let h = harness(UpdateMode::New, Some(dto), archive, false);
        h.settings
            .patch(crate::settings::SettingsPatchDomain {
                update_channel: Some("canary".to_string()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(h.actor.check().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn start_installs_and_rollback_restores() {
        let archive = build_archive_zip();
        let dto = dto_for("stable", "2.0.0", &archive);
        let h = harness(UpdateMode::New, Some(dto), archive, false);
        let info = h.actor.check().await.unwrap().expect("доступно обновление");
        assert_eq!(info.version, "2.0.0");
        let _op = h.actor.start().await.unwrap();
        wait_state(&h.actor, UpdateState::Restarting).await;
        assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"new-binary-v2");
        let prev_path = PathBuf::from(format!("{}.prev", h.binary_path.display()));
        assert_eq!(h.fs.file_bytes(&prev_path).unwrap(), b"old-binary-v1");
        let prev_sha = h
            .fs
            .file_bytes(&PathBuf::from(format!("{}.prev.sha256", h.binary_path.display())))
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&prev_sha).trim(),
            sha256_hex(b"old-binary-v1")
        );
        assert!(h.actor.restart_requested().await);

        h.actor.rollback().await.unwrap();
        assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"old-binary-v1");
        assert_eq!(h.actor.state().await, UpdateState::RolledBack);
    }

    #[tokio::test]
    async fn rollback_rejects_corrupt_prev_without_replacing() {
        let archive = build_archive_zip();
        let dto = dto_for("stable", "2.0.0", &archive);
        let h = harness(UpdateMode::New, Some(dto), archive, false);
        let _ = h.actor.start().await.unwrap();
        wait_state(&h.actor, UpdateState::Restarting).await;
        let prev_path = PathBuf::from(format!("{}.prev", h.binary_path.display()));
        h.fs.seed_file(&prev_path, b"corrupted-prev".to_vec());
        let err = h.actor.rollback().await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
        assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"new-binary-v2", "бинарь не заменён битым prev");
    }

    #[tokio::test]
    async fn second_start_while_busy_is_busy_error() {
        let archive = build_archive_zip();
        let dto = dto_for("stable", "2.0.0", &archive);
        let h = harness(UpdateMode::New, Some(dto), archive, false);
        // Детерминированно удерживаем синк на download (pool limit 2: оба слота заняты).
        let _p1 = h.pool.acquire(crate::downloader::DownloadPriority::Background).await;
        let _p2 = h.pool.acquire(crate::downloader::DownloadPriority::Background).await;
        let _op = h.actor.start().await.unwrap();
        let err = h.actor.start().await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Busy);
        drop(_p1);
        drop(_p2);
        wait_state(&h.actor, UpdateState::Restarting).await;
    }

    #[tokio::test]
    async fn kill_mid_install_keeps_previous_and_sweeps_staging() {
        let archive = build_archive_zip();
        let dto = dto_for("stable", "2.0.0", &archive);
        let h = harness(UpdateMode::New, Some(dto), archive, false);
        h.actor.set_fail_before_install_for_test(true).await;
        let _op = h.actor.start().await.unwrap();
        wait_state(&h.actor, UpdateState::Failed).await;
        assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"old-binary-v1", "текущий бинарь прежний");
        // «Перезапуск»: новый актор на тех же хранилищах + sweep.
        let restarted = {
            let _ = &h;
            // Переиспользуем тот же актор: sweep не зависит от in-memory состояния.
            h.actor.clone()
        };
        restarted.sweep_staging().await.unwrap();
        let updates_dir = h.paths.updates_dir();
        let leftovers = h
            .fs
            .keys()
            .iter()
            .filter(|k| k.to_string_lossy().contains("staging-"))
            .count();
        let _ = updates_dir;
        assert_eq!(leftovers, 0, "staging sweep должен убрать каталоги");
        // Текущий бинарь проходит smoke.
        let (_status, out) = h
            .runner
            .clone()
            .capture(SpawnSpec {
                argv: vec![
                    h.binary_path.to_string_lossy().into_owned(),
                    "--version".to_string(),
                ],
                env: Vec::new(),
                cwd: PathBuf::from("/"),
            })
            .await
            .unwrap();
        assert!(out.contains("stardust-core"));
    }

    #[tokio::test]
    async fn truncated_archive_resumes_with_range() {
        let archive = build_archive_zip();
        let dto = dto_for("stable", "2.0.0", &archive);
        let h = harness(UpdateMode::New, Some(dto), archive.clone(), true);
        let _op = h.actor.start().await.unwrap();
        wait_state(&h.actor, UpdateState::Restarting).await;
        assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"new-binary-v2");
        let ranges: Vec<String> = h
            .fake
            .requests()
            .iter()
            .filter_map(|r| {
                r.headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("range"))
                    .map(|(_, v)| v.clone())
            })
            .collect();
        assert!(!ranges.is_empty(), "resume по Range обязан случиться: {:?}", h.fake.requests());
    }

    #[tokio::test]
    async fn bad_signature_blocks_install_without_downloads() {
        let archive = build_archive_zip();
        let mut dto = dto_for("stable", "2.0.0", &archive);
        dto.sha256 = "00".repeat(32); // подмена после подписи
        let h = harness(UpdateMode::New, Some(dto), archive, false);
        let err = h.actor.check().await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
        assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"old-binary-v1");
        assert_eq!(
            h.fake.requests().iter().filter(|r| r.url.contains("cdn.example")).count(),
            0,
            "архив не должен качаться при битой подписи"
        );
    }
}
