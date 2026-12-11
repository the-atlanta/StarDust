//! ProcessGuard (И-14): одна игра по тройке `(pid, start_time, exe_path)`.
//! Запись — LocalStore `process_guard:current` + файл сессии в инстансе
//! (только на старте; heartbeat обновляет только LocalStore).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, ErrorKind, Result};
use crate::paths::DataPaths;
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::local_store::LocalStore;
use crate::ports::process::{ProcessInfo, ProcessRunner};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessAlive {
    Alive(ProcessInfo),
    Dead,
    ReusedPid,
    UnknownPlatform,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredSession {
    pub session_id: String,
    pub instance_key: String,
    pub pid: u32,
    pub launched_at_ms: i64,
    pub last_heartbeat_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GuardRecord {
    pid: u32,
    start_time: u64,
    exe_path: String,
    session_id: String,
    instance_key: String,
    launched_at_ms: i64,
    last_heartbeat_ms: i64,
}

const TABLE: &str = "process_guard";
const CURRENT_KEY: &str = "current";

pub struct ProcessGuard {
    store: Arc<dyn LocalStore>,
    fs: Arc<dyn FileSystem>,
    probe: Arc<dyn ProcessRunner>,
    clock: Arc<dyn Clock>,
    paths: Option<DataPaths>,
}

impl ProcessGuard {
    pub fn new(
        store: Arc<dyn LocalStore>,
        fs: Arc<dyn FileSystem>,
        probe: Arc<dyn ProcessRunner>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self { store, fs, probe, clock, paths: None }
    }

    pub fn with_paths(
        store: Arc<dyn LocalStore>,
        fs: Arc<dyn FileSystem>,
        probe: Arc<dyn ProcessRunner>,
        clock: Arc<dyn Clock>,
        paths: DataPaths,
    ) -> Self {
        Self { store, fs, probe, clock, paths: Some(paths) }
    }

    async fn load_record(&self) -> Result<Option<GuardRecord>> {
        match self.store.get(TABLE, CURRENT_KEY).await? {
            Some(bytes) => Ok(Some(serde_json::from_slice(&bytes).map_err(|_| {
                DomainError::new(ErrorKind::CorruptState, "process_guard.corrupt", false)
            })?)),
            None => Ok(None),
        }
    }

    async fn save_record(&self, record: &GuardRecord) -> Result<()> {
        let bytes = serde_json::to_vec(record).expect("GuardRecord сериализуется");
        self.store.put(TABLE, CURRENT_KEY, &bytes).await
    }

    pub async fn record_launch(
        &self,
        pid: u32,
        start_time: u64,
        exe_path: &str,
        session_id: &str,
        launched_at_ms: i64,
    ) -> Result<()> {
        self.record_launch_with_instance(pid, start_time, exe_path, "", session_id, launched_at_ms)
            .await
    }

    pub async fn record_launch_with_instance(
        &self,
        pid: u32,
        start_time: u64,
        exe_path: &str,
        instance_key: &str,
        session_id: &str,
        launched_at_ms: i64,
    ) -> Result<()> {
        let record = GuardRecord {
            pid,
            start_time,
            exe_path: exe_path.to_string(),
            session_id: session_id.to_string(),
            instance_key: instance_key.to_string(),
            launched_at_ms,
            last_heartbeat_ms: launched_at_ms,
        };
        self.save_record(&record).await?;
        if let (Some(paths), Some(key)) = (
            &self.paths,
            crate::modpack::executor::parse_instance_key_string(instance_key),
        ) {
            let bytes = serde_json::to_vec(&record).expect("GuardRecord сериализуется");
            let _ = self
                .fs
                .write_atomic(&paths.instance_dir(&key).join("session.json"), &bytes, 0o600)
                .await;
        }
        Ok(())
    }

    pub async fn heartbeat(&self, session_id: &str) -> Result<()> {
        let mut record = match self.load_record().await? {
            Some(record) => record,
            None => {
                return Err(DomainError::new(
                    ErrorKind::NotFound,
                    "process_guard.no_session",
                    false,
                ))
            }
        };
        if record.session_id != session_id {
            return Err(DomainError::new(
                ErrorKind::NotFound,
                "process_guard.session_mismatch",
                false,
            ));
        }
        record.last_heartbeat_ms = self.clock.now_ms();
        self.save_record(&record).await
    }

    pub async fn clear(&self) -> Result<()> {
        self.store.delete(TABLE, CURRENT_KEY).await
    }

    pub async fn check_alive(&self) -> Result<ProcessAlive> {
        let record = match self.load_record().await? {
            Some(record) => record,
            None => return Ok(ProcessAlive::Dead),
        };
        let info = match self.probe.probe(record.pid).await {
            Ok(Some(info)) => info,
            Ok(None) => return Ok(ProcessAlive::Dead),
            Err(_) => return Ok(ProcessAlive::UnknownPlatform),
        };
        if info.pid == record.pid
            && info.start_time == record.start_time
            && info.exe_path == record.exe_path
        {
            Ok(ProcessAlive::Alive(info))
        } else {
            Ok(ProcessAlive::ReusedPid)
        }
    }

    /// Рекорд сессии (жив процесс или уже мёртв — решает вызывающий через
    /// `check_alive`): Task 5 превратит его в pending-сессию.
    pub async fn recover_on_start(&self) -> Result<Option<RecoveredSession>> {
        Ok(self.load_record().await?.map(|record| RecoveredSession {
            session_id: record.session_id,
            instance_key: record.instance_key,
            pid: record.pid,
            launched_at_ms: record.launched_at_ms,
            last_heartbeat_ms: record.last_heartbeat_ms,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeFileSystem, FakeProcessRunner, InMemoryLocalStore};
    use crate::ports::process::SpawnSpec;
    use std::path::PathBuf;

    async fn spawned(runner: &FakeProcessRunner) -> (u32, ProcessInfo) {
        let pid = runner
            .spawn(SpawnSpec {
            output: None,
                argv: vec!["/fake/java/bin/java".to_string(), "-jar".to_string(), "game.jar".to_string()],
                env: Vec::new(),
                cwd: PathBuf::from("/"),
            })
            .await
            .unwrap();
        let info = runner.probe(pid).await.unwrap().expect("процесс есть");
        (pid, info)
    }

    fn guard(
        runner: Arc<FakeProcessRunner>,
        clock: Arc<ManualClock>,
    ) -> ProcessGuard {
        ProcessGuard::new(
            Arc::new(InMemoryLocalStore::new()),
            Arc::new(FakeFileSystem::new()),
            runner,
            clock,
        )
    }

    #[tokio::test]
    async fn probe_matches_all_three_fields() {
        let runner = Arc::new(FakeProcessRunner::new());
        let clock = Arc::new(ManualClock::new(1_000));
        let guard = guard(runner.clone(), clock.clone());
        let (pid, info) = spawned(&runner).await;
        guard
            .record_launch(pid, info.start_time, &info.exe_path, "sess-1", 1_000)
            .await
            .unwrap();
        match guard.check_alive().await.unwrap() {
            ProcessAlive::Alive(found) => assert_eq!(found, info),
            other => panic!("ожидался Alive, получено {other:?}"),
        }
        clock.advance_ms(2_000);
        guard.heartbeat("sess-1").await.unwrap();
        let recovered = guard.recover_on_start().await.unwrap().expect("сессия");
        assert_eq!(recovered.last_heartbeat_ms, 3_000);
        assert_eq!(recovered.pid, pid);
    }

    #[tokio::test]
    async fn reused_pid_is_not_alive() {
        let runner = Arc::new(FakeProcessRunner::new());
        let guard = guard(runner.clone(), Arc::new(ManualClock::new(0)));
        let (pid, info) = spawned(&runner).await;
        guard
            .record_launch(pid, info.start_time, &info.exe_path, "sess-1", 0)
            .await
            .unwrap();
        // Тот же pid, но exe подменён — это уже не наша игра.
        runner.set_exe_path(pid, "/some/other/binary");
        assert_eq!(guard.check_alive().await.unwrap(), ProcessAlive::ReusedPid);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn probe_returns_triple_or_none() {
        let runner = crate::ports::process::RealProcessRunner::new();
        let pid = std::process::id();
        let info = runner
            .probe(pid)
            .await
            .unwrap()
            .expect("свой pid обязан пробиваться на macOS");
        assert_eq!(info.pid, pid);
        assert!(info.start_time > 0, "start_time > 0: {info:?}");
        assert!(!info.exe_path.is_empty(), "exe_path непуст: {info:?}");
    }

    #[tokio::test]
    async fn dead_process_is_dead() {
        let runner = Arc::new(FakeProcessRunner::new());
        let guard = guard(runner.clone(), Arc::new(ManualClock::new(0)));
        let (pid, info) = spawned(&runner).await;
        guard
            .record_launch(pid, info.start_time, &info.exe_path, "sess-1", 0)
            .await
            .unwrap();
        runner.kill(pid).await.unwrap();
        assert_eq!(guard.check_alive().await.unwrap(), ProcessAlive::Dead);
    }
}
