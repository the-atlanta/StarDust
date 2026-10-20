//! stardust-watcher --await (SPEC §2.7): тупой до предела.
//!
//!   stardust-watcher --await <envelope-path>
//!
//! Конверт запуска (SPEC §2.7): {magic, size, abi_version, payload}.
//! Несовпадение abi_version = явный отказ, не UB. M0: payload несёт
//! путь лаунчера для exec-возврата; spawn игры и launch-план придут в M4
//! (watcher — родитель игры, ревью №3а).
//!
//! Без tokio/UI/HTTP; краш-репорт отправляет воскрешённый UI.
//! Бюджет: ≤ 1.5 МБ RSS, musl static, panic=abort (SPEC §2.20).

#![forbid(unsafe_code)]

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Магия конверта: "SDW1" — дешёвая проверка «это вообще наш файл».
const MAGIC: &[u8; 4] = b"SDW1";
/// ABI-версия конверта (явная, не семвер; ревью №3).
const ABI_VERSION: u32 = 1;
/// Размер заголовка: magic + size + abi_version.
const HEADER_LEN: usize = 12;
/// Потолок конверта M0: пути, не контент.
const MAX_ENVELOPE: usize = 1 << 20;

fn usage() -> ! {
    eprintln!("stardust-watcher --await <envelope-path>");
    std::process::exit(2);
}

fn fatal(message: &str) -> ! {
    eprintln!("stardust-watcher: {message}");
    std::process::exit(1)
}

/// Распарсенный конверт M0: путь лаунчера для exec-возврата.
struct Envelope {
    launcher_path: PathBuf,
}

fn read_envelope(path: &Path) -> Envelope {
    let raw = match std::fs::read(path) {
        Ok(r) => r,
        Err(e) => fatal(&format!("не прочитать конверт {}: {e}", path.display())),
    };
    if raw.len() > MAX_ENVELOPE {
        fatal("конверт длиннее потолка 1 МиБ");
    }
    if raw.len() < HEADER_LEN {
        fatal("конверт короче заголовка (12 байт)");
    }
    if &raw[0..4] != MAGIC {
        fatal("конверт: не SDW1-магия");
    }
    let size = u32::from_le_bytes(raw[4..8].try_into().expect("4 байта есть")) as usize;
    let abi = u32::from_le_bytes(raw[8..12].try_into().expect("4 байта есть"));
    if abi != ABI_VERSION {
        fatal(&format!(
            "конверт: abi_version {abi} != {ABI_VERSION} — несовпадение версий, явный отказ"
        ));
    }
    if size != raw.len() - HEADER_LEN {
        fatal(&format!(
            "конверт: size={size}, а payload {} байт",
            raw.len() - HEADER_LEN
        ));
    }
    let payload = &raw[HEADER_LEN..];
    // Payload M0: launcher_path как UTF-8 строка без NUL.
    let launcher = match std::str::from_utf8(payload) {
        Ok(s) if !s.is_empty() && !s.contains('\0') => s.to_string(),
        _ => fatal("конверт: payload M0 — путь лаунчера (UTF-8 без NUL)"),
    };
    Envelope { launcher_path: PathBuf::from(launcher) }
}

/// Записать конверт (используется лаунчером в M4; в M0 — в тестах).
pub fn write_envelope(path: &Path, launcher_path: &Path) -> std::io::Result<()> {
    let payload = launcher_path.to_string_lossy();
    let mut buf = Vec::with_capacity(HEADER_LEN + payload.len());
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(&ABI_VERSION.to_le_bytes());
    buf.extend_from_slice(payload.as_bytes());
    std::fs::write(path, buf)
}

/// Проверить цель ДО exec (ревью №3г: после exec процесса не существует,
/// «fallback-таймаут» невозможен — вместо него предпроверка).
fn check_executable(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

fn write_result(envelope_path: &Path, exit_code: i32) {
    // Файл результата рядом с конвертом: UI прочитает его после возврата.
    let result_path = envelope_path.with_extension("result");
    match std::fs::File::create(&result_path) {
        Ok(mut f) => {
            let _ = f.write_all(format!("{exit_code}\n").as_bytes());
            let _ = f.sync_all();
        }
        Err(e) => fatal(&format!("не создать файл результата: {e}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut await_mode = false;
    let mut envelope_path: Option<PathBuf> = None;
    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--await" => await_mode = true,
            other if !other.starts_with('-') => envelope_path = Some(PathBuf::from(other)),
            _ => usage(),
        }
    }
    if !await_mode {
        usage();
    }
    let envelope_path = match envelope_path {
        Some(p) => p,
        None => usage(),
    };

    let envelope = read_envelope(&envelope_path);

    if !check_executable(&envelope.launcher_path) {
        fatal(&format!(
            "лаунчер не существует/не файл: {}",
            envelope.launcher_path.display()
        ));
    }

    // M0: игры ещё нет (spawn — M4, watcher станет родителем игры).
    // Пишем результат и возвращаем управление лаунчеру через exec.
    write_result(&envelope_path, 0);

    let err = Command::new(&envelope.launcher_path).exec();
    fatal(&format!("exec {}: {err}", envelope.launcher_path.display()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_roundtrip() {
        let dir = std::env::temp_dir().join(format!("stardust-watcher-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("tempdir");
        let path = dir.join("test.sdw1");
        write_envelope(&path, Path::new("/usr/bin/stardust")).expect("write");
        let env = read_envelope(&path);
        assert_eq!(env.launcher_path, PathBuf::from("/usr/bin/stardust"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
