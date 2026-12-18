//! Платформенные сервисы StarDust (`stardust-os`): пути установки, запуск
//! модулей с трубами stdin/stdout, ярлыки на рабочем столе, привязка к
//! родительской консоли и Job Object (Windows). Один интерфейс
//! [`PlatformServices`] на все ОС; расхождения по cfg — только ярлыки и
//! консоль.

#![feature(
    unix_kill_process_group, unix_send_signal, process_setsid, path_absolute_method, nonpoison_mutex, sync_nonpoison,
    duration_constants, try_blocks, default_field_values, likely_unlikely, iter_map_windows,
    once_cell_try, string_replace_in_place, yeet_expr, postfix_match, mut_ref,
    half_open_range_patterns_in_slices, derive_from, splat, contracts, profiling_marker_api,
    field_projections, extern_types, unsafe_fields, inherent_associated_types
)]
#![cfg_attr(windows, feature(
    windows_process_extensions_desktop, windows_process_extensions_force_quotes,
    windows_process_extensions_raw_attribute, windows_process_extensions_startupinfo,
    windows_process_extensions_async_pipes, windows_by_handle
))]
#![allow(incomplete_features, unused_features)]

use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command};

/// Инжектируемый getter переменных окружения: `Some(значение)` либо `None`,
/// если переменной нет. Дефолт — `std::env::var`; тесты подставляют фейк
/// (паттерн `from_sources` из telemetry) и не трогают настоящее окружение.
pub type EnvGetter = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Ошибка платформенных сервисов.
#[derive(Debug)]
pub enum OsError {
    Io(std::io::Error),
}

impl std::fmt::Display for OsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OsError::Io(e) => write!(f, "ошибка ввода-вывода: {e}"),
        }
    }
}

impl std::error::Error for OsError {}

impl From<std::io::Error> for OsError {
    fn from(e: std::io::Error) -> Self {
        OsError::Io(e)
    }
}

/// Что запустить: программу с аргументами, дополнительным окружением и
/// необязательным рабочим каталогом.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<PathBuf>,
}

/// Трубы запущенного модуля: запись в stdin, чтение stdout строками
/// (`BufReader` поверх `ChildStdout`) и ручка процесса.
pub struct ChildPipes {
    pub stdin: ChildStdin,
    pub stdout: BufReader<ChildStdout>,
    pub child: Child,
}

impl ChildPipes {
    /// Завершить процесс вместе с группой процессов (Unix: новая сессия из
    /// `setsid`, Windows: сам процесс).
    pub fn kill_tree(&mut self) -> Result<(), OsError> {
        #[cfg(unix)]
        {
            use std::os::unix::process::ChildExt;
            self.child.kill_process_group().map_err(OsError::Io)
        }
        #[cfg(not(unix))]
        {
            self.child.kill().map_err(OsError::Io)
        }
    }
}

/// Единая точка платформенных сервисов: пути, запуск модулей, ярлыки.
pub trait PlatformServices: Send + Sync {
    /// Корень установки StarDust (см. [`RealPlatform::install_dir`]).
    fn install_dir(&self) -> PathBuf;
    /// Папка данных старого лаунчера (`com.stardust.launcher`), источник
    /// автопереноса входа; `None`, если базу (домашний каталог / APPDATA)
    /// определить не удалось.
    fn legacy_dir(&self) -> Option<PathBuf>;
    /// Staging встроенного бандла: `<install>/.bundle/archive-<short>`.
    fn staging_dir(&self, bundle_short: &str) -> PathBuf;
    /// Запустить модуль с трубами stdin/stdout (`stderr` наследуется).
    fn spawn_module(&self, spec: &ModuleSpec) -> Result<ChildPipes, OsError>;
    /// Ярлыки на рабочем столе в корень `root`, таргет — GUI-модуль `gui_exe`.
    /// На не-Windows пока no-op.
    fn create_shortcuts(&self, root: &Path, gui_exe: &Path);
}

/// Реальная платформа текущей ОС; пути строятся от getter окружения.
pub struct RealPlatform {
    env: EnvGetter,
}

impl Default for RealPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl RealPlatform {
    /// Платформа с настоящим окружением процесса.
    pub fn new() -> Self {
        Self::with_env(|name| std::env::var(name).ok())
    }

    /// Платформа с инжектируемым getter окружения (тесты).
    pub fn with_env(getter: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self {
        Self {
            env: Box::new(getter),
        }
    }

    /// Значение переменной окружения; пустое/пробельное считается отсутствующим.
    fn var(&self, name: &str) -> Option<String> {
        (self.env)(name).and_then(|v| {
            let trimmed = v.trim().to_owned();
            (!trimmed.is_empty()).then_some(trimmed)
        })
    }
}

impl PlatformServices for RealPlatform {
    fn install_dir(&self) -> PathBuf {
        // По образцу installer `default_install_dir`: LOCALAPPDATA (Windows)
        // побеждает, иначе HOME/.local/share, иначе относительный fallback.
        // Проверка не cfg-гейтится: на не-Windows LOCALAPPDATA в реальном
        // окружении обычно не задана, а тесты тем самым одинаковы на всех ОС.
        if let Some(local) = self.var("LOCALAPPDATA") {
            return PathBuf::from(local).join("StarDust");
        }
        if let Some(home) = self.var("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("StarDust");
        }
        PathBuf::from("./StarDust")
    }

    fn legacy_dir(&self) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        #[cfg(windows)]
        if let Some(appdata) = self.var("APPDATA") {
            candidates.push(PathBuf::from(appdata).join("com.stardust.launcher"));
        }
        if let Some(home) = self.var("HOME") {
            let home = PathBuf::from(home);
            #[cfg(target_os = "macos")]
            candidates.push(
                home.join("Library")
                    .join("Application Support")
                    .join("com.stardust.launcher"),
            );
            #[cfg(target_os = "linux")]
            candidates.push(home.join(".config").join("com.stardust.launcher"));
            #[cfg(windows)]
            candidates.push(
                home.join("AppData")
                    .join("Roaming")
                    .join("com.stardust.launcher"),
            );
        }
        // Как core `DataPaths::legacy_launcher_dir`: первый кандидат с
        // session.json, иначе первый кандидат; кандидатов нет — None.
        candidates
            .iter()
            .find(|dir| dir.join("session.json").exists())
            .cloned()
            .or_else(|| candidates.into_iter().next())
    }

    fn staging_dir(&self, bundle_short: &str) -> PathBuf {
        self.install_dir()
            .join(".bundle")
            .join(format!("archive-{bundle_short}"))
    }

    fn spawn_module(&self, spec: &ModuleSpec) -> Result<ChildPipes, OsError> {
        let mut command = Command::new(&spec.program);
        command
            .args(&spec.args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        // GUI-подсистема родителя + консольный ребёнок = лишнее окно консоли
        // на Windows: CREATE_NO_WINDOW прячет его (трубы не страдают).
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.setsid(true);
        }
        for (key, value) in &spec.env {
            command.env(key, value);
        }
        if let Some(cwd) = &spec.cwd {
            command.current_dir(cwd);
        }
        let mut child = command.spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| {
            OsError::Io(std::io::Error::other("у child нет stdin при Stdio::piped"))
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            OsError::Io(std::io::Error::other("у child нет stdout при Stdio::piped"))
        })?;
        Ok(ChildPipes {
            stdin,
            stdout: BufReader::new(stdout),
            child,
        })
    }

    fn create_shortcuts(&self, root: &Path, gui_exe: &Path) {
        #[cfg(windows)]
        {
            // PowerShell не раскрывает %VAR%: путь собираем из настоящего
            // значения USERPROFILE (getter платформы — тот же, что для путей).
            let desktop = self
                .var("USERPROFILE")
                .map(|up| PathBuf::from(up).join("Desktop"))
                .unwrap_or_else(|| PathBuf::from("Desktop"));
            let script = shortcut_script(root, gui_exe, &desktop);
            let _ = Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .status();
        }
        #[cfg(not(windows))]
        {
            let _ = (root, gui_exe);
        }
    }
}

/// PowerShell-скрипт двух ярлыков: обычный и GPUI — оба на GUI-модуль,
/// режим задаётся аргументом (`--mode=update` / `--mode=update --gpui`).
#[allow(dead_code)]
fn shortcut_script(root: &Path, gui_exe: &Path, desktop: &Path) -> String {
    fn quoted(path: &Path) -> String {
        // Одинарная кавычка внутри одинарных кавычек PowerShell удваивается.
        format!("'{}'", path.display().to_string().replace('\'', "''"))
    }
    let make = |lnk: &str, arguments: &str| {
        format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut({});\
             $s.TargetPath={};$s.Arguments='{}';$s.WorkingDirectory={};$s.Save()",
            quoted(&desktop.join(lnk)),
            quoted(gui_exe),
            arguments.replace('\'', "''"),
            quoted(root),
        )
    };
    format!(
        "{};{}",
        make("StarDust.lnk", "--mode=update"),
        make("StarDust GPUI.lnk", "--mode=update --gpui")
    )
}

/// Прицепиться к консоли родителя, если она есть (Windows; не-Windows — no-op).
/// Нужно процессам без своей консоли, чтобы вывод шёл в консоль родителя.
pub fn attach_console_if_parent() {
    #[cfg(windows)]
    unsafe {
        // ATTACH_PARENT_PROCESS = (DWORD)-1. Ошибка игнорируется: у процесса
        // уже может быть своя консоль либо родителя без консоли.
        AttachConsole(u32::MAX);
    }
}

#[cfg(windows)]
type WinHandle = *mut std::ffi::c_void;

#[cfg(windows)]
extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
    fn CreateJobObjectW(attributes: *const std::ffi::c_void, name: *const u16) -> WinHandle;
    fn SetInformationJobObject(
        job: WinHandle,
        class: u32,
        info: *const std::ffi::c_void,
        length: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: WinHandle, process: WinHandle) -> i32;
    fn CloseHandle(handle: WinHandle) -> i32;
}

/// RAII-ручка Job Object: пока жив guard, закрытие job убьёт дочерние
/// процессы (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`). На не-Windows — пустой.
#[must_use = "guard из kill_on_close_guard нужно держать живым, иначе job закроется сразу"]
pub struct KillOnCloseGuard {
    #[cfg(windows)]
    job: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl Drop for KillOnCloseGuard {
    fn drop(&mut self) {
        if !self.job.is_null() {
            unsafe {
                CloseHandle(self.job);
            }
        }
    }
}

/// Завернуть `child` в Job Object с `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`:
/// закрытие job (drop возвращённого guard) убьёт child. На не-Windows —
/// no-op v1: там убийство — через `child.kill()` в drop-обёртке вызывающего.
///
/// Возвращённый guard обязан жить, пока child нужен живым: `let _guard =
/// kill_on_close_guard(child);` Если проигнорировать возврат, guard закроет
/// job в конце выражения и child будет убит сразу.
#[must_use = "guard из kill_on_close_guard нужно держать живым, иначе job закроется сразу"]
pub fn kill_on_close_guard(child: &Child) -> KillOnCloseGuard {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
        const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;

        #[repr(C)]
        struct IoCounters {
            read_operation_count: u64,
            write_operation_count: u64,
            other_operation_count: u64,
            read_transfer_count: u64,
            write_transfer_count: u64,
            other_transfer_count: u64,
        }

        #[repr(C)]
        struct BasicLimitInformation {
            per_process_user_time_limit: i64,
            per_job_user_time_limit: i64,
            limit_flags: u32,
            minimum_working_set_size: usize,
            maximum_working_set_size: usize,
            active_process_limit: u32,
            affinity: usize,
            priority_class: u32,
            scheduling_class: u32,
        }

        #[repr(C)]
        struct ExtendedLimitInformation {
            basic_limit_information: BasicLimitInformation,
            io_info: IoCounters,
            process_memory_limit: usize,
            job_memory_limit: usize,
            peak_process_memory_used: usize,
            peak_job_memory_used: usize,
        }

        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return KillOnCloseGuard { job };
            }
            let mut limits: ExtendedLimitInformation = std::mem::zeroed();
            limits.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let configured = SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                &limits as *const ExtendedLimitInformation as *const std::ffi::c_void,
                std::mem::size_of::<ExtendedLimitInformation>() as u32,
            );
            let assigned = configured != 0
                && AssignProcessToJobObject(job, child.as_raw_handle() as WinHandle) != 0;
            if !assigned {
                CloseHandle(job);
                return KillOnCloseGuard {
                    job: std::ptr::null_mut(),
                };
            }
            KillOnCloseGuard { job }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        KillOnCloseGuard {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    /// Платформа с фейковым env: тесты не трогают настоящее окружение
    /// процесса (паттерн инжектируемого getter из telemetry `from_sources`).
    fn platform_with(vars: &[(&str, &str)]) -> RealPlatform {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        RealPlatform::with_env(move |name| map.get(name).cloned())
    }

    #[test]
    fn install_dir_prefers_localappdata() {
        let os = platform_with(&[
            ("LOCALAPPDATA", r"C:\Users\Test\AppData\Local"),
            ("HOME", "/home/test"),
        ]);
        assert_eq!(
            os.install_dir(),
            PathBuf::from(r"C:\Users\Test\AppData\Local").join("StarDust")
        );
    }

    #[test]
    fn install_dir_falls_back_to_home_local_share() {
        let os = platform_with(&[("HOME", "/home/test")]);
        assert_eq!(
            os.install_dir(),
            PathBuf::from("/home/test").join(".local/share/StarDust")
        );
    }

    #[test]
    fn install_dir_falls_back_to_relative_without_env() {
        let os = platform_with(&[]);
        assert_eq!(os.install_dir(), PathBuf::from("./StarDust"));
    }

    #[test]
    fn staging_dir_contains_bundle_and_short() {
        let os = platform_with(&[("HOME", "/home/test")]);
        let staging = os.staging_dir("abc12345");
        assert_eq!(
            staging,
            os.install_dir().join(".bundle").join("archive-abc12345")
        );
        let text = staging.display().to_string();
        assert!(text.contains(".bundle"), "{text}");
        assert!(text.contains("archive-abc12345"), "{text}");
    }

    #[test]
    fn legacy_dir_none_without_env() {
        let os = platform_with(&[]);
        assert_eq!(os.legacy_dir(), None);
    }

    #[test]
    fn spawn_module_missing_program_is_err() {
        let os = platform_with(&[]);
        let spec = ModuleSpec {
            program: PathBuf::from("stardust-definitely-missing-module-xyz"),
            args: vec![],
            env: vec![],
            cwd: None,
        };
        assert!(matches!(os.spawn_module(&spec), Err(OsError::Io(_))));
    }

    #[cfg(unix)]
    #[test]
    fn spawn_module_passes_env_to_child_stdout() {
        use std::io::Read;
        let os = platform_with(&[]);
        let spec = ModuleSpec {
            program: PathBuf::from("/bin/sh"),
            args: vec![
                "-c".to_string(),
                "printf %s \"$STARDUST_OS_TEST_HELLO\"".to_string(),
            ],
            env: vec![("STARDUST_OS_TEST_HELLO".to_string(), "привет".to_string())],
            cwd: None,
        };
        let mut pipes = os.spawn_module(&spec).expect("spawn sh");
        let mut out = String::new();
        pipes.stdout.read_to_string(&mut out).expect("stdout child");
        assert_eq!(out, "привет");
        assert!(pipes.child.wait().expect("wait child").success());
    }

    #[test]
    fn shortcut_script_points_at_gui_with_mode_args() {
        let script = shortcut_script(
            Path::new("/install"),
            Path::new("/install/stardust-gui.exe"),
            Path::new("/home/test/Desktop"),
        );
        assert!(script.contains("StarDust.lnk"), "{script}");
        assert!(script.contains("StarDust GPUI.lnk"), "{script}");
        assert!(script.contains("stardust-gui.exe"), "{script}");
        assert!(script.contains("$s.Arguments='--mode=update'"), "{script}");
        assert!(
            script.contains("$s.Arguments='--mode=update --gpui'"),
            "{script}"
        );
        assert!(
            script.contains("$s.WorkingDirectory='/install'"),
            "{script}"
        );
    }
}
