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
//! Бюджет: ≤ 1.5 МБ RSS, musl static, panic=immediate-abort (SPEC §2.20).
//! Ноль core::fmt в рантайме: все сообщения — ручные байтовые записи
//! (fmt-машинерия — заметная доля RSS микро-бинаря, 20.10.2026).

#![forbid(unsafe_code)]

use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode};

/// Магия конверта: "SDW1" — дешёвая проверка «это вообще наш файл».
const MAGIC: &[u8; 4] = b"SDW1";
/// ABI-версия конверта (явная, не семвер; ревью №3).
const ABI_VERSION: u32 = 1;
/// Размер заголовка: magic + size + abi_version.
const HEADER_LEN: usize = 12;
/// Потолок конверта M0: пути, не контент.
const MAX_ENVELOPE: usize = 1 << 20;

/// Записать байты в stderr без fmt (write-семантика, игнор ошибок).
fn err_write(parts: &[&[u8]]) {
    let mut err = std::io::stderr().lock();
    for p in parts {
        let _ = err.write_all(p);
    }
}

fn usage() -> ! {
    err_write(&[b"stardust-watcher --await <envelope-path>\n"]);
    std::process::exit(2);
}

/// parts — сегменты сообщения (статика + динамические байты), без fmt.
fn fatal(parts: &[&[u8]]) -> ! {
    err_write(&[b"stardust-watcher: "]);
    err_write(parts);
    err_write(&[b"\n"]);
    std::process::exit(1)
}

/// i32 -> десятичные байты (единственное число, которое мы печатаем: exit code).
fn write_i32(mut n: i32, out: &mut Vec<u8>) {
    if n < 0 {
        out.push(b'-');
        n = -n;
    }
    let mut buf = [0u8; 10]; // i32 максимум 10 цифр
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(&buf[i..]);
}

/// Распарсенный конверт M0: путь лаунчера для exec-возврата.
struct Envelope {
    launcher_path: Vec<u8>, // байты пути (OsStr), без UTF-8-рассуждений
}

fn read_envelope(path: &Path) -> Envelope {
    let raw = match std::fs::read(path) {
        Ok(r) => r,
        Err(_) => fatal(&[
            "не прочитать конверт ".as_bytes(),
            path.as_os_str().as_bytes(),
        ]),
    };
    if raw.len() > MAX_ENVELOPE {
        fatal(&["конверт длиннее потолка 1 МиБ".as_bytes()]);
    }
    if raw.len() < HEADER_LEN {
        fatal(&["конверт короче заголовка (12 байт)".as_bytes()]);
    }
    if raw[0..4] != MAGIC[..] {
        fatal(&["конверт: не SDW1-магия".as_bytes()]);
    }
    // Длина проверена выше — читаем поля без try_into.
    let size = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let abi = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    if abi != ABI_VERSION {
        fatal(&["конверт: abi_version не та — несовпадение версий, явный отказ".as_bytes()]);
    }
    if size != raw.len() - HEADER_LEN {
        fatal(&["конверт: size не сходится с длиной payload".as_bytes()]);
    }
    let payload = &raw[HEADER_LEN..];
    // Payload M0: путь лаунчера как байты, непустой, без NUL.
    if payload.is_empty() || payload.contains(&0) {
        fatal(&["конверт: payload M0 — путь лаунчера (непустой, без NUL)".as_bytes()]);
    }
    Envelope {
        launcher_path: payload.to_vec(),
    }
}

/// Записать конверт (используется лаунчером в M4; в M0 — в тестах).
#[allow(dead_code)] // в рантайме M0 не вызывается; gc-sections выкинет
pub fn write_envelope(path: &Path, launcher_path: &Path) -> std::io::Result<()> {
    let payload = launcher_path.as_os_str().as_bytes();
    let mut buf = Vec::with_capacity(HEADER_LEN + payload.len());
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(&ABI_VERSION.to_le_bytes());
    buf.extend_from_slice(payload);
    std::fs::write(path, buf)
}

/// Проверить цель ДО exec (ревью №3г: после exec процесса не существует,
/// «fallback-таймаут» невозможен — вместо него предпроверка).
fn check_executable(path: &[u8]) -> bool {
    std::fs::metadata(std::ffi::OsStr::from_bytes(path))
        .map(|m| m.is_file())
        .unwrap_or(false)
}

fn write_result(envelope_path: &Path, exit_code: i32) {
    // Файл результата рядом с конвертом: UI прочитает его после возврата.
    let mut name = envelope_path.as_os_str().as_bytes().to_vec();
    name.extend_from_slice(b".result");
    match std::fs::File::create(std::ffi::OsStr::from_bytes(&name)) {
        Ok(mut f) => {
            let mut buf = Vec::with_capacity(12);
            write_i32(exit_code, &mut buf);
            buf.push(b'\n');
            let _ = f.write_all(&buf);
            let _ = f.sync_all();
        }
        Err(_) => fatal(&["не создать файл результата".as_bytes()]),
    }
}

fn main() -> ExitCode {
    let mut await_mode = false;
    let mut envelope_path: Option<Vec<u8>> = None;
    for arg in std::env::args_os().skip(1) {
        let bytes = arg.as_os_str().as_bytes();
        if bytes == b"--await" {
            await_mode = true;
        } else if !bytes.starts_with(b"-") {
            envelope_path = Some(bytes.to_vec());
        } else {
            usage();
        }
    }
    if !await_mode {
        usage();
    }
    let envelope_path = match envelope_path {
        Some(p) => p,
        None => usage(),
    };
    let envelope_path = std::ffi::OsStr::from_bytes(&envelope_path);

    let envelope = read_envelope(Path::new(envelope_path));

    if !check_executable(&envelope.launcher_path) {
        fatal(&[
            "лаунчер не существует/не файл: ".as_bytes(),
            &envelope.launcher_path,
        ]);
    }

    // M0: игры ещё нет (spawn — M4, watcher станет родителем игры).
    // Пишем результат и возвращаем управление лаунчеру через exec.
    write_result(Path::new(envelope_path), 0);

    let err = Command::new(std::ffi::OsStr::from_bytes(&envelope.launcher_path)).exec();
    let _ = err; // exec вернулся = ошибка; текст не тащим (fmt-free)
    fatal(&["exec лаунчера не удался".as_bytes()]);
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
        assert_eq!(env.launcher_path, b"/usr/bin/stardust");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
