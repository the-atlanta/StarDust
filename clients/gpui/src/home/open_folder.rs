//! Открыть папку в файловом менеджере ОС (как reveal у macOS-клиента).
//! Пути сюда приходят только из ядра (state), ничего не выдумываем.

/// Открыть каталог системным обработчиком; ошибки молча игнорируем —
/// кнопка не должна ломать экран, если ОС отказала.
pub(crate) fn open_folder(path: &str) {
    if super::fixture::enabled() {
        return;
    }
    if !std::path::Path::new(path).is_dir() {
        return;
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    return;
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    {
        let _ = cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    }
}

/// Родитель пути файла (папка лога ядра) — из пути, отданного ядром.
pub(crate) fn parent_dir(path: &str) -> Option<String> {
    std::path::Path::new(path).parent().map(|p| p.to_string_lossy().into_owned())
}
