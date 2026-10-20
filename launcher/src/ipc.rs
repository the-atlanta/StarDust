//! IPC по unix-сокету (SPEC §2.13): `status`, `screenshot <path>`,
//! `kill-game`. Сокет — точка single-instance (ревью №5, полный арбитраж
//! в M4); в M0 — только status/ping.
//!
//! Протокол: одна строка команды -> одна JSON-строка ответа, соединение
//! закрывается. Токены разделены пробелами (без shell-экранирования).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

use serde_json::{json, Value};

use stardust_machine::telemetry;

/// Имя сокета в runtime-dir.
pub const SOCKET_NAME: &str = "stardust.sock";

/// Ответ на команду.
#[derive(Debug)]
pub struct Reply {
    pub ok: bool,
    pub payload: Value,
}

impl Reply {
    pub fn ok(payload: Value) -> Self {
        Reply { ok: true, payload }
    }
    pub fn err(message: impl Into<String>) -> Self {
        Reply { ok: false, payload: json!({ "error": message.into() }) }
    }
    pub fn to_json_line(&self) -> String {
        let mut map = match &self.payload {
            Value::Object(m) => m.clone(),
            other => {
                let mut m = serde_json::Map::new();
                m.insert("result".to_string(), other.clone());
                m
            }
        };
        map.insert("ok".to_string(), json!(self.ok));
        Value::Object(map).to_string()
    }
}

/// Путь сокета: $STARDUST_SOCKET (тесты/переопределение) >
/// $XDG_RUNTIME_DIR/stardust/stardust.sock > data-dir/stardust.sock.
pub fn socket_path(data_dir: &std::path::Path) -> PathBuf {
    if let Some(explicit) = std::env::var_os("STARDUST_SOCKET") {
        return PathBuf::from(explicit);
    }
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = PathBuf::from(runtime).join("stardust");
        if std::fs::create_dir_all(&dir).is_ok() {
            return dir.join(SOCKET_NAME);
        }
    }
    data_dir.join(SOCKET_NAME)
}

/// IPC-сервер: блокирующий accept-цикл (в M0 отдельный поток; когда UI
/// получит event-loop, accept уедет в него — ревью №20: accept спит,
/// wakeups в idle не тратит).
pub struct IpcServer {
    listener: UnixListener,
    path: PathBuf,
}

/// Обработчик команд: машина снимает координату, остальное — заглушки этапов.
pub trait CommandHandler: Send + 'static {
    fn status(&self) -> Value;
    fn screenshot(&self, path: &str) -> Result<(), String>;
    fn kill_game(&self) -> Result<(), String>;
}

impl IpcServer {
    /// Поднять сокет. Если файл уже есть — проверяем, жив ли за ним
    /// процесс (ревью №5, single-instance): живой = ошибка AlreadyExists,
    /// мёртвый (стейл от краха) — удаляем и биндимся.
    pub fn bind(path: PathBuf) -> std::io::Result<IpcServer> {
        if path.exists() {
            match UnixStream::connect(&path) {
                Ok(_) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        format!("сокет {} уже обслуживается живым процессом", path.display()),
                    ));
                }
                Err(_) => {
                    // Стейл-сокет от краха: удаляем.
                    std::fs::remove_file(&path)?;
                }
            }
        }
        let listener = UnixListener::bind(&path)?;
        Ok(IpcServer { listener, path })
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Цикл accept -> read line -> handle -> write JSON line. Блокирующий.
    pub fn serve<H: CommandHandler>(self, handler: H) {
        for stream in self.listener.incoming() {
            match stream {
                Ok(stream) => {
                    let reply = handle_connection(stream, &handler);
                    if let Err(e) = reply {
                        eprintln!("ipc: соединение: {e}");
                    }
                }
                Err(e) => eprintln!("ipc: accept: {e}"),
            }
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn handle_connection<H: CommandHandler>(
    stream: UnixStream,
    handler: &H,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let reply = dispatch(line.trim(), handler);
    let mut out = reply.to_json_line();
    out.push('\n');
    let mut stream = stream;
    stream.write_all(out.as_bytes())?;
    Ok(())
}

/// Разбор команды -> ответ. Команды из SPEC §2.13; неизвестные — ошибка.
fn dispatch<H: CommandHandler>(line: &str, handler: &H) -> Reply {
    let mut tokens = line.split_whitespace();
    let cmd = tokens.next().unwrap_or("");
    match cmd {
        "status" => Reply::ok(handler.status()),
        "screenshot" => match tokens.next() {
            Some(path) => match handler.screenshot(path) {
                Ok(()) => Reply::ok(json!({ "path": path })),
                Err(e) => Reply::err(format!("screenshot: {e}")),
            },
            None => Reply::err("screenshot: нужен путь"),
        },
        "kill-game" => match handler.kill_game() {
            Ok(()) => Reply::ok(json!({ "killed": true })),
            Err(e) => Reply::err(e),
        },
        "ping" => Reply::ok(json!({ "pong": true, "rss_mb": telemetry::rss_mb() })),
        "" => Reply::err("пустая команда"),
        other => Reply::err(format!("неизвестная команда {other:?}; есть: status, screenshot <path>, kill-game, ping")),
    }
}

/// Клиент (stardustctl): отправить команду, прочитать JSON-строку ответа.
/// В M0 не используется бинарём (клиент — отдельный stardustctl); станет
/// общим с появлением общего IPC-крейта в M1.
#[allow(dead_code)]
pub fn request(path: &std::path::Path, command: &str) -> Result<Value, String> {
    let mut stream = UnixStream::connect(path)
        .map_err(|e| format!("не подключиться к {}: {e}", path.display()))?;
    stream
        .write_all(command.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .and_then(|_| stream.shutdown(std::net::Shutdown::Write))
        .map_err(|e| format!("запись в сокет: {e}"))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|e| format!("чтение ответа: {e}"))?;
    serde_json::from_str(line.trim()).map_err(|e| format!("ответ не JSON: {e}: {line:?}"))
}
