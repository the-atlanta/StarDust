//! Смена дизайна (switch) и регистрация самозапущенного лаунчера.
//! Часть impl `LauncherSupervisor` из `mod.rs` (лимит 300 строк/файл).

use std::path::PathBuf;

use crate::error::{DomainError, ErrorKind, Result};
use crate::launcher_supervisor::{conflict, LauncherSupervisor, LauncherVariantKind};

/// Разрешает голое имя бинаря поиском по PATH (конфиг по умолчанию
/// `stardust-gpui`); абсолютные/относительные пути не трогает.
pub(super) fn resolve_on_path(name: &str) -> PathBuf {
    if name.contains('/') {
        return PathBuf::from(name);
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(name)
}

#[derive(Debug)]
pub struct SwitchOutcome {
    pub pid: i64,
    pub variant: LauncherVariantKind,
    pub killed_previous: bool,
}

fn now_ms() -> i64 {
    use crate::ports::clock::Clock as _;
    crate::ports::SystemClock.now_ms()
}

impl LauncherSupervisor {
    /// Смена дизайна: остановить текущий трекаемый лаунчер (только
    /// при safe_to_stop или явном force) и detached запустить другой
    /// вариант. Бинарь цели проверяется ДО остановки: отказ запуска
    /// не оставляет пользователя вообще без лаунчера. Тот же вариант —
    /// идемпотентный no-op. Никогда не трогает игру (terminate бьёт
    /// только по pid трекаемого лаунчера).
    pub fn switch_to(&self, variant: LauncherVariantKind, force: bool) -> Result<SwitchOutcome> {
        let _guard = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        let current = self.current();
        if let Some(existing) = &current {
            if existing.variant == variant {
                tracing::trace!(pid = existing.pid, "launcher supervisor: switch to current variant, no-op");
                return Ok(SwitchOutcome {
                    pid: i64::from(existing.pid),
                    variant,
                    killed_previous: false,
                });
            }
        }
        let binary = self.paths.for_variant(variant).to_path_buf();
        if !binary.exists() {
            tracing::trace!(path = %binary.display(), variant = variant.as_str(), "launcher supervisor: switch target missing, current untouched");
            return Err(DomainError::new(ErrorKind::NotFound, "launcher.binary_not_found", false));
        }
        let mut killed_previous = false;
        if let Some(existing) = current {
            let safe = self.safe_to_stop();
            tracing::trace!(
                pid = existing.pid,
                target = variant.as_str(),
                force,
                safe,
                "launcher supervisor: switch stop requested"
            );
            if !force && !safe {
                return Err(conflict("launcher.unsafe_to_stop"));
            }
            self.terminate(existing.pid);
            self.set_state(None);
            killed_previous = true;
        }
        let (pid, _) = self.launch_inner(variant)?;
        tracing::info!(pid, variant = variant.as_str(), killed_previous, "launcher supervisor: switched design");
        Ok(SwitchOutcome { pid, variant, killed_previous })
    }

    /// Регистрация лаунчера, поднятого не ядром: ядро берёт его под
    /// трекинг только если pid жив и исполняет именно allowlist-
    /// бинарь (полный путь) этого варианта из конфига ядра (защита от pid-reuse
    /// и произвольных pid от клиента). Живой другой лаунчер — отказ.
    pub fn register(&self, pid: i32, variant: LauncherVariantKind) -> Result<(i64, LauncherVariantKind)> {
        if pid <= 0 {
            return Err(DomainError::new(ErrorKind::InvalidInput, "launcher.bad_pid", false));
        }
        let _guard = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = self.current() {
            if existing.pid == pid && existing.variant == variant {
                return Ok((i64::from(pid), variant));
            }
            return Err(conflict("launcher.already_running"));
        }
        let binary = self.paths.for_variant(variant);
        // Усыновляем только положительно подтверждённый pid.
        if self.alive_and_ours(pid, binary) != Some(true) {
            tracing::trace!(pid, variant = variant.as_str(), "launcher supervisor: register refused (not our binary)");
            return Err(DomainError::new(
                ErrorKind::InvalidInput,
                "launcher.register_refused",
                false,
            ));
        }
        let started_at_ms = now_ms();
        self.set_state(Some(crate::launcher_supervisor::SupervisedState {
            pid,
            variant,
            started_at_ms,
        }));
        tracing::info!(pid, variant = variant.as_str(), "launcher supervisor: self-registered launcher adopted");
        Ok((i64::from(pid), variant))
    }

    #[cfg(unix)]
    fn is_zombie(pid: i32) -> bool {
        // Убитый лаунчер — наш прямой ребёнок: до wait() он зомби,
        // kill(pid, 0) на зомби успешен, ждать его бессмысленно.
        std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "state="])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).contains('Z'))
            .unwrap_or(false)
    }

    #[cfg(unix)]
    pub(super) fn terminate(&self, pid: i32) {
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
        for _ in 0..20 {
            if unsafe { libc::kill(pid, 0) } != 0 || Self::is_zombie(pid) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        tracing::trace!(pid, decision = "SIGTERM timeout, SIGKILL", "launcher supervisor: escalate");
        unsafe {
            libc::kill(pid, libc::SIGKILL);
        }
    }

    #[cfg(windows)]
    pub(super) fn terminate(&self, pid: i32) {
        super::win::terminate(pid);
    }
}
