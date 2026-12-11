//! LaunchActor: автомат запуска игры (гейты до скачиваний, фазы weighted
//! progress, watchdog по тройке процесса). Токен ygg идёт только в argv
//! игры — никогда в логи, снапшоты и ошибки.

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
use crate::modpack::planner::resolve_conflicts;
use crate::modpack::ModpackCore;
use crate::operations::{OperationRegistry, WeightedProgress};
use crate::paths::{DataPaths, InstanceKey};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::process::{ProcessRunner, SpawnSpec};
use crate::settings::SettingsActor;

mod game_log;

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
    /// `None` только в тестах: боевой запуск всегда идёт с инжектором.
    pub agent: Option<Arc<agent::YggAgent>>,
    /// Сторонние моды/паки (поведение оригинального лаунчера); `None` в тестах.
    pub external: Option<Arc<external::ExternalMods>>,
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

pub mod agent;
pub mod external;
mod external_scan;
mod crash;
mod exec;
mod ops;
mod run;
mod start;


#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests2;
#[cfg(test)]
mod tests3;
#[cfg(test)]
mod tests_external;
