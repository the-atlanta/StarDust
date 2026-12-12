//! Порт процессов: spawn/wait/kill/probe. Одна игра по тройке
//! `(pid, start_time, exe_path)` проверяется вызывающим (И-14).

use std::path::PathBuf;

use async_trait::async_trait;

use crate::error::Result;

#[cfg(windows)]
#[path = "taskbar_windows.rs"]
mod taskbar_windows;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnSpec {
    /// Файл для stdout и stderr процесса; `None` — вывод отбрасывается.
    pub output: Option<std::path::PathBuf>,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitStatus {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub start_time: u64,
    pub exe_path: String,
}

#[async_trait]
pub trait ProcessRunner: Send + Sync {
    async fn spawn(&self, spec: SpawnSpec) -> Result<u32>;
    async fn try_wait(&self, pid: u32) -> Result<Option<ExitStatus>>;
    async fn kill(&self, pid: u32) -> Result<()>;
    async fn probe(&self, pid: u32) -> Result<Option<ProcessInfo>>;
    /// Запуск с захватом вывода (для `java --version`): default — честный
    /// unsupported для адаптеров без реализации.
    async fn capture(&self, _spec: SpawnSpec) -> Result<(ExitStatus, String)> {
        Err(crate::error::DomainError::new(
            crate::error::ErrorKind::Unspecified,
            "process.capture_unsupported",
            false,
        ))
    }
}

/// Реальный раннер на `tokio::process` (Unix: сигналы через ExitStatusExt).
/// probe процессов, запущенных не нами: Linux — /proc, macOS — `ps`,
/// остальные платформы — Err (ProcessGuard честно покажет UnknownPlatform).
pub struct RealProcessRunner {
    children: std::sync::Mutex<std::collections::HashMap<u32, tokio::process::Child>>,
    starts: std::sync::Mutex<std::collections::HashMap<u32, (u64, String)>>,
}

impl RealProcessRunner {
    pub fn new() -> Self {
        Self {
            children: std::sync::Mutex::new(std::collections::HashMap::new()),
            starts: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    fn command(spec: &SpawnSpec) -> std::result::Result<tokio::process::Command, crate::error::DomainError> {
        let (program, args) = spec.argv.split_first().ok_or_else(|| {
            crate::error::DomainError::new(crate::error::ErrorKind::InvalidInput, "process.empty_argv", false)
        })?;
        let mut cmd = tokio::process::Command::new(program);
        cmd.args(args).current_dir(&spec.cwd);
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(path) = &spec.output {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            // Нет файла — запускаем без захвата, игра важнее.
            if let Ok(file) = std::fs::File::create(path) {
                if let Ok(copy) = file.try_clone() {
                    cmd.stdout(file).stderr(copy);
                }
            }
        }
        Ok(cmd)
    }
}

impl Default for RealProcessRunner {
    fn default() -> Self {
        Self::new()
    }
}

fn exit_status_of(status: std::process::ExitStatus) -> ExitStatus {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        return ExitStatus {
            code: status.code(),
            signal: status.signal(),
        };
    }
    #[allow(unreachable_code)]
    ExitStatus { code: status.code(), signal: None }
}

#[async_trait]
impl ProcessRunner for RealProcessRunner {
    async fn spawn(&self, spec: SpawnSpec) -> Result<u32> {
        let mut cmd = Self::command(&spec)?;
        let program = spec.argv.first().cloned().unwrap_or_default();
        let child = cmd.spawn().map_err(|e| crate::error::DomainError::from_io(&e))?;
        let pid = child.id().unwrap_or(0);
        #[cfg(windows)]
        taskbar_windows::join_group(pid);
        let start_time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.starts
            .lock()
            .expect("RealProcessRunner mutex отравлен")
            .insert(pid, (start_time, program));
        self.children
            .lock()
            .expect("RealProcessRunner mutex отравлен")
            .insert(pid, child);
        Ok(pid)
    }

    async fn try_wait(&self, pid: u32) -> Result<Option<ExitStatus>> {
        let mut children = self.children.lock().expect("RealProcessRunner mutex отравлен");
        match children.get_mut(&pid) {
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => Ok(Some(exit_status_of(status))),
                Ok(None) => Ok(None),
                Err(e) => Err(crate::error::DomainError::from_io(&e)),
            },
            None => Err(crate::error::DomainError::new(
                crate::error::ErrorKind::NotFound,
                "process.not_found",
                false,
            )),
        }
    }

    async fn kill(&self, pid: u32) -> Result<()> {
        let mut children = self.children.lock().expect("RealProcessRunner mutex отравлен");
        match children.get_mut(&pid) {
            Some(child) => child
                .start_kill()
                .map_err(|e| crate::error::DomainError::from_io(&e)),
            None => Err(crate::error::DomainError::new(
                crate::error::ErrorKind::NotFound,
                "process.not_found",
                false,
            )),
        }
    }

    async fn probe(&self, pid: u32) -> Result<Option<ProcessInfo>> {
        if let Some((start_time, exe)) = self
            .starts
            .lock()
            .expect("RealProcessRunner mutex отравлен")
            .get(&pid)
            .cloned()
        {
            return Ok(Some(ProcessInfo { pid, start_time, exe_path: exe }));
        }
        #[cfg(target_os = "linux")]
        {
            return Ok(crate::minecraft::probe_linux::probe_process(pid).await);
        }
        #[cfg(target_os = "macos")]
        {
            return Ok(crate::minecraft::probe_macos::probe_process(pid).await);
        }
        #[cfg(target_os = "windows")]
        {
            return Ok(crate::minecraft::probe_windows::probe_process(pid).await);
        }
        #[allow(unreachable_code)]
        Err(crate::error::DomainError::new(
            crate::error::ErrorKind::Unspecified,
            "process.probe_unsupported_platform",
            false,
        ))
    }

    async fn capture(&self, spec: SpawnSpec) -> Result<(ExitStatus, String)> {
        let mut cmd = Self::command(&spec)?;
        cmd.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let out = cmd.output().await.map_err(|e| crate::error::DomainError::from_io(&e))?;
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        Ok((exit_status_of(out.status), text))
    }
}
