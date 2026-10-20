//! stardust — бинарь лаунчера StarDust (M0: каркас машины).
//!
//! Поднимает: журнал+replay (stardust-machine), телеметрию, IPC-сокет
//! (status/screenshot/kill-game по SPEC §2.13) и ждёт. UI появится в M1.

// Сгенерировано stardust-graph из docs/machine/machine.kdl.
// dead_code: скелет M0 использует не все координаты. match_*: codegen
// выдаёт каноничные match-таблицы (одинаковая форма для всех осей);
// clippy-стиль к ним не применяем — регенерация затрёт правки.
#[allow(dead_code, clippy::match_single_binding, clippy::match_like_matches_macro)]
mod generated;
mod ipc;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use stardust_machine::clock::{SystemClock, SystemEntropy};
use stardust_machine::telemetry::{self, Trace};

use crate::ipc::{CommandHandler, IpcServer};

// Зависимости-каркасы M0: упоминаем крейты, чтобы workspace собирался
// целиком (M1+ подключит их по-настоящему).
use stardust_actors as _;
use stardust_core as _;
use stardust_ui as _;

/// data-dir лаунчера: $STARDUST_DATA_DIR или ~/.local/share/stardust.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("STARDUST_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".local/share/stardust")
}

/// Оси машины в порядке machine.kdl: вычисляются из вкомпилированной
/// спеки (stardust-graph) — единственный источник истины.
fn axes() -> Vec<(String, String)> {
    stardust_graph::axes_table()
}

/// Обработчик IPC-команд поверх живой машины.
struct Handler {
    machine: Mutex<stardust_machine::Machine>,
}

impl CommandHandler for Handler {
    fn status(&self) -> serde_json::Value {
        let m = self.machine.lock().expect("мьютекс машины не отравлен");
        let snapshot: serde_json::Map<String, serde_json::Value> = m
            .snapshot()
            .into_iter()
            .map(|(axis, coord)| (axis, serde_json::Value::String(coord)))
            .collect();
        let pending: Vec<String> = m
            .journal
            .pending()
            .iter()
            .map(|e| format!("{}:{}->{}", e.axis, e.event, e.to))
            .collect();
        serde_json::json!({
            "coords": snapshot,
            "pending_intents": pending,
            "rss_mb": telemetry::rss_mb(),
        })
    }

    fn screenshot(&self, _path: &str) -> Result<(), String> {
        // Headless-рендер в PNG — фича M1 (Chroix); команда объявлена в
        // протоколе с M0, чтобы контракт IPC не менялся.
        Err("screenshot появится в M1 (Chroix display list)".to_string())
    }

    fn kill_game(&self) -> Result<(), String> {
        // Game-актор появится в M4; сейчас игры нет по определению.
        Err("игры нет: game-актор появится в M4".to_string())
    }
}

fn main() {
    let dir = data_dir();
    let clock = Arc::new(SystemClock);
    let entropy = Arc::new(SystemEntropy);

    let (machine, boot) = match stardust_machine::Machine::boot(&dir, &axes(), clock.clone(), entropy) {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("stardust: не открыть машину в {}: {e}", dir.display());
            std::process::exit(1);
        }
    };

    let mut trace = match Trace::open(&dir) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("stardust: не открыть телеметрию: {e}");
            std::process::exit(1);
        }
    };
    let snapshot: Vec<String> = machine
        .snapshot()
        .iter()
        .map(|(a, c)| format!("{a}/{c}"))
        .collect();
    let _ = trace.emit(
        &*clock,
        "boot",
        serde_json::json!({
            "coords": snapshot,
            "replayed_transitions": boot.replay.transitions.len(),
            "orphaned_intents": boot.replay.orphaned_intents.len(),
            "truncated_bytes": boot.replay.truncated_bytes,
        }),
    );

    let socket = ipc::socket_path(&dir);
    let server = match IpcServer::bind(socket) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("stardust: не поднять IPC-сокет: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("stardust: M0-каркас поднят, сокет {}", server.path().display());
    eprintln!("stardust: координаты: {}", snapshot.join(" "));

    // Блокирующий accept-цикл: в M0 это и есть весь процесс; UI-loop
    // заберёт accept в свой поток в M1 (accept спит — wakeups не тратит).
    server.serve(Handler { machine: Mutex::new(machine) });
}
