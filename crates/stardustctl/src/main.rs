//! stardustctl — IPC CLI (SPEC §2.13): status / screenshot <path> / kill-game.
//!
//! M0: реализован `status` (печатает координаты машины) и ping;
//! screenshot — честная ошибка до M1, kill-game — до M4.

use std::path::PathBuf;

use serde_json::Value;

const SOCKET_NAME: &str = "stardust.sock";

fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("STARDUST_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".local/share/stardust")
}

fn socket_path(data_dir: &std::path::Path) -> PathBuf {
    if let Some(explicit) = std::env::var_os("STARDUST_SOCKET") {
        return PathBuf::from(explicit);
    }
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        let candidate = PathBuf::from(runtime).join("stardust").join(SOCKET_NAME);
        if candidate.exists() {
            return candidate;
        }
    }
    data_dir.join(SOCKET_NAME)
}

/// Отправить команду и прочитать JSON-строку ответа.
/// Дублирует launcher::ipc::request без зависимости на бинарь:
/// стек протокола M0 — 30 строк, общий крейт появится в M1 с UI.
fn request(path: &std::path::Path, command: &str) -> Result<Value, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(path)
        .map_err(|e| format!("не подключиться к {}: {e} (лаунчер запущен?)", path.display()))?;
    stream
        .write_all(command.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .and_then(|_| stream.shutdown(std::net::Shutdown::Write))
        .map_err(|e| format!("запись в сокет: {e}"))?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(|e| format!("чтение ответа: {e}"))?;
    serde_json::from_str(line.trim()).map_err(|e| format!("ответ не JSON: {e}: {line:?}"))
}

fn usage() -> ! {
    eprintln!("stardustctl — IPC к лаунчеру StarDust");
    eprintln!("  stardustctl status            координаты машины");
    eprintln!("  stardustctl ping              живость + RSS");
    eprintln!("  stardustctl screenshot <png>  headless-рендер (M1)");
    eprintln!("  stardustctl kill-game         убить игру (M4)");
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match args.first().map(String::as_str) {
        Some("status") => "status".to_string(),
        Some("ping") => "ping".to_string(),
        Some("screenshot") => match args.get(1) {
            Some(path) => format!("screenshot {path}"),
            None => usage(),
        },
        Some("kill-game") => "kill-game".to_string(),
        _ => usage(),
    };

    let sock = socket_path(&data_dir());
    let reply = match request(&sock, &command) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("stardustctl: {e}");
            std::process::exit(1);
        }
    };

    if reply.get("ok") != Some(&Value::Bool(true)) {
        let err = reply
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("неизвестная ошибка");
        eprintln!("stardustctl: {err}");
        std::process::exit(1);
    }

    // status печатает координаты в читаемом виде; остальное — сырой JSON.
    if command == "status" {
        // Порядок осей — канонический (machine.kdl): auth, sync, game, update.
        const ORDER: [&str; 4] = ["auth", "sync", "game", "update"];
        if let Some(coords) = reply.get("coords").and_then(Value::as_object) {
            for axis in ORDER {
                if let Some(coord) = coords.get(axis).and_then(Value::as_str) {
                    println!("{axis}/{coord}");
                }
            }
        }
        if let Some(mb) = reply.get("rss_mb").and_then(Value::as_f64) {
            println!("rss_mb={mb}");
        }
        let pending = reply
            .get("pending_intents")
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        if pending > 0 {
            println!("pending_intents={pending} (орфанные intent'ы — крах между intent и ack)");
        }
    } else {
        println!("{}", serde_json::to_string_pretty(&reply).unwrap_or_else(|_| reply.to_string()));
    }
}
