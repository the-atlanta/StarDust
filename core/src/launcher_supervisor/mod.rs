//! Супервизор лаунчеров: ядро запускает GUI detached (setsid, без
//! зависимости от родителя) и убивает только трекаемый pid.
//! Состояние персистится в `<data_dir>/launcher/state.json` и
//! переживает рестарт ядра; мёртвый/чужой pid чистится при запросе.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, ErrorKind, Result};
use crate::minecraft::launch::LaunchActor;
use crate::operations::OperationRegistry;

// Тесты на shell-скриптах и сигналах; Windows-ветки супервизора пока нет.
#[cfg(all(test, unix))]
mod tests;
mod pid_check;
mod switch;

pub use switch::SwitchOutcome;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LauncherVariantKind {
    Macos,
    Gpui,
}

impl LauncherVariantKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            LauncherVariantKind::Macos => "macos",
            LauncherVariantKind::Gpui => "gpui",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LauncherPaths {
    pub macos: PathBuf,
    pub gpui: PathBuf,
}

impl LauncherPaths {
    /// Пути бинарей из env конфига ядра (явный env — единственный
    /// канал конфигурации; лаунчер ядро не конфигурирует).
    pub fn from_env() -> Self {
        Self {
            macos: std::env::var("STARDUST_LAUNCHER_PATH_MACOS")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("/Applications/Stardust.app/Contents/MacOS/Stardust")),
            gpui: std::env::var("STARDUST_LAUNCHER_PATH_GPUI")
                .map(PathBuf::from)
                .unwrap_or_else(|_| switch::resolve_on_path("stardust-gpui")),
        }
    }

    pub fn for_variant(&self, variant: LauncherVariantKind) -> &Path {
        match variant {
            LauncherVariantKind::Macos => &self.macos,
            LauncherVariantKind::Gpui => &self.gpui,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SupervisedState {
    pid: i32,
    variant: LauncherVariantKind,
    started_at_ms: i64,
}

pub struct LauncherSupervisor {
    registry: Arc<OperationRegistry>,
    launch: Option<LaunchActor>,
    paths: LauncherPaths,
    state_path: PathBuf,
    state: Mutex<Option<SupervisedState>>,
    /// Сериализует launch/kill/switch/register: два параллельных
    /// switch не должны дважды спавнить или гоняться за pid.
    serial: Mutex<()>,
}

pub struct LauncherView {
    pub alive: bool,
    pub pid: i64,
    pub variant: Option<LauncherVariantKind>,
    pub started_at_ms: i64,
    pub safe_to_stop: bool,
}

fn conflict(code: &'static str) -> DomainError {
    DomainError::new(ErrorKind::Conflict, code, false)
}

impl LauncherSupervisor {
    pub fn new(
        registry: Arc<OperationRegistry>,
        launch: Option<LaunchActor>,
        paths: LauncherPaths,
        data_root: &Path,
    ) -> Self {
        let state_path = data_root.join("launcher").join("state.json");
        let loaded = std::fs::read(&state_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<SupervisedState>(&bytes).ok());
        Self {
            registry,
            launch,
            paths,
            state_path,
            state: Mutex::new(loaded),
            serial: Mutex::new(()),
        }
    }

    pub fn from_env(
        registry: Arc<OperationRegistry>,
        launch: Option<LaunchActor>,
        data_root: &Path,
    ) -> Arc<Self> {
        Arc::new(Self::new(registry, launch, LauncherPaths::from_env(), data_root))
    }

    fn persist(&self, state: &Option<SupervisedState>) {
        let Some(parent) = self.state_path.parent() else { return };
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
        match state {
            Some(state) => {
                if let Ok(payload) = serde_json::to_string(state) {
                    let tmp = self.state_path.with_extension("json.tmp");
                    if std::fs::write(&tmp, payload.as_bytes()).is_ok() {
                        let _ = std::fs::rename(&tmp, &self.state_path);
                    }
                }
            }
            None => {
                let _ = std::fs::remove_file(&self.state_path);
            }
        }
    }

    fn set_state(&self, next: Option<SupervisedState>) {
        if let Ok(mut slot) = self.state.lock() {
            *slot = next.clone();
        }
        self.persist(&next);
    }

    fn safe_to_stop(&self) -> bool {
        let game_running = self.launch.as_ref().map(|l| l.is_running()).unwrap_or(false);
        self.registry.active_count() == 0 && !game_running
    }

    fn current(&self) -> Option<SupervisedState> {
        let snapshot = self.state.lock().ok().and_then(|slot| slot.clone())?;
        let binary = self.paths.for_variant(snapshot.variant);
        // Не смогли проверить — трекинг не теряем.
        if self.alive_and_ours(snapshot.pid, binary).unwrap_or(true) {
            Some(snapshot)
        } else {
            tracing::trace!(
                pid = snapshot.pid,
                variant = snapshot.variant.as_str(),
                "launcher supervisor: stale state cleared (dead or foreign pid)"
            );
            self.set_state(None);
            None
        }
    }

    pub fn state_view(&self) -> LauncherView {
        match self.current() {
            Some(state) => LauncherView {
                alive: true,
                pid: i64::from(state.pid),
                variant: Some(state.variant),
                started_at_ms: state.started_at_ms,
                safe_to_stop: self.safe_to_stop(),
            },
            None => LauncherView {
                alive: false,
                pid: 0,
                variant: None,
                started_at_ms: 0,
                safe_to_stop: false,
            },
        }
    }

    pub fn launch(&self, variant: LauncherVariantKind) -> Result<(i64, LauncherVariantKind)> {
        let _guard = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        self.launch_inner(variant)
    }

    pub(super) fn launch_inner(
        &self,
        variant: LauncherVariantKind,
    ) -> Result<(i64, LauncherVariantKind)> {
        if let Some(existing) = self.current() {
            if existing.variant == variant {
                tracing::trace!(pid = existing.pid, "launcher supervisor: already running, idempotent");
                return Ok((i64::from(existing.pid), variant));
            }
            return Err(conflict("launcher.already_running"));
        }
        let binary = self.paths.for_variant(variant).to_path_buf();
        if !binary.exists() {
            tracing::trace!(path = %binary.display(), variant = variant.as_str(), "launcher supervisor: binary missing");
            return Err(DomainError::new(ErrorKind::NotFound, "launcher.binary_not_found", false));
        }
        let mut command = Command::new(&binary);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            // Лаунчер живёт долго и не должен наследовать чужие fd. На macOS
            // pipe+CLOEXEC не атомарны: параллельный spawn мог отдать лаунчеру
            // write-конец пайпа соседнего `ps`, и тот ждал EOF до выхода
            // лаунчера. Потолок — страховка от огромного RLIMIT_NOFILE.
            let fd_limit = unsafe { libc::getdtablesize() }.min(65_536);
            unsafe {
                command.pre_exec(move || {
                    for fd in 3..fd_limit {
                        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                    }
                    if libc::setsid() == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        let mut child = command.spawn().map_err(|err| {
            tracing::trace!(path = %binary.display(), error = %err, "launcher supervisor: spawn failed");
            DomainError::new(ErrorKind::Unspecified, "launcher.spawn_failed", true)
        })?;
        let pid = child.id() as i32;
        // wait() в отдельном потоке: завершившийся лаунчер не остаётся зомби.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        let started_at_ms = {
            use crate::ports::clock::Clock as _;
            crate::ports::SystemClock.now_ms()
        };
        tracing::info!(pid, path = %binary.display(), variant = variant.as_str(), "launcher supervisor: launched detached");
        self.set_state(Some(SupervisedState { pid, variant, started_at_ms }));
        Ok((i64::from(pid), variant))
    }

    /// Убивает только трекаемый лаунчер. Без force — только при
    /// safe_to_stop (иначе typed отказ; force — осознанное действие).
    pub fn kill(&self, force: bool) -> Result<bool> {
        let _guard = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        self.kill_inner(force)
    }

    pub(super) fn kill_inner(&self, force: bool) -> Result<bool> {
        let Some(current) = self.current() else {
            return Ok(false);
        };
        let safe = self.safe_to_stop();
        tracing::trace!(
            pid = current.pid,
            force,
            safe,
            active_operations = self.registry.active_count(),
            "launcher supervisor: kill requested"
        );
        if !force && !safe {
            return Err(conflict("launcher.unsafe_to_stop"));
        }
        self.terminate(current.pid);
        self.set_state(None);
        tracing::info!(pid = current.pid, force, "launcher supervisor: killed");
        Ok(true)
    }
}
