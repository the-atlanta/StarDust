//! Проверка «pid жив и исполняет именно наш бинарь» (защита от pid-reuse
//! и чужих процессов с тем же именем файла): сравниваются полные
//! канонические пути.

use std::path::{Path, PathBuf};

use crate::launcher_supervisor::LauncherSupervisor;

#[cfg(target_os = "macos")]
fn executable_of(pid: i32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if len <= 0 {
        return None;
    }
    buf.truncate(len as usize);
    Some(std::ffi::OsString::from_vec(buf).into())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn executable_of(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// Скрипт-обёртка исполняется shell'ом, путь скрипта виден только в argv:
/// `<shell> <путь> [аргументы]`. Путь сравнивается целиком (в нём могут
/// быть пробелы). `None` — `ps` не запустился.
#[cfg(unix)]
fn shell_runs_script(pid: i32, exe: &Path, binary: &Path) -> Option<bool> {
    let shell = exe.file_name().and_then(|n| n.to_str());
    if !matches!(shell, Some("sh" | "bash" | "dash" | "zsh")) {
        return Some(false);
    }
    let out = std::process::Command::new("ps")
        .args(["-ww", "-p", &pid.to_string(), "-o", "args="])
        .output()
        .ok()?;
    let args = String::from_utf8_lossy(&out.stdout);
    let rest = args.trim().split_once(' ').map(|(_, rest)| rest).unwrap_or("");
    let path = binary.display().to_string();
    Some(rest == path || rest.starts_with(&format!("{path} ")))
}

impl LauncherSupervisor {
    /// `Some(true)` — жив и наш; `Some(false)` — мёртв или чужой;
    /// `None` — проверить не удалось.
    pub(super) fn alive_and_ours(&self, pid: i32, binary: &Path) -> Option<bool> {
        #[cfg(unix)]
        {
            if unsafe { libc::kill(pid, 0) } != 0 {
                return Some(false);
            }
            // У зомби и чужого пользователя пути нет — это не наш лаунчер.
            let Some(exe) = executable_of(pid) else {
                return Some(false);
            };
            let same = matches!(
                (std::fs::canonicalize(&exe), std::fs::canonicalize(binary)),
                (Ok(running), Ok(ours)) if running == ours
            );
            let verdict = if same { Some(true) } else { shell_runs_script(pid, &exe, binary) };
            tracing::trace!(
                pid,
                path = %binary.display(),
                exe = %exe.display(),
                ?verdict,
                "launcher supervisor: pid check"
            );
            verdict
        }
        #[cfg(windows)]
        {
            let Some(exe) = super::win::executable_of(pid) else {
                return Some(false);
            };
            Some(matches!(
                (std::fs::canonicalize(&exe), std::fs::canonicalize(binary)),
                (Ok(running), Ok(ours)) if running == ours
            ))
        }
    }
}
