//! Общее состояние ядра + однопоточный отправитель телеметрии
//! (аналог singleThreadScheduledExecutor у стороны A: отправки сериализованы,
//! тик не блокируется на сети).

use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::config::Config;

pub struct TelemetryState {
    pub config: Option<Config>,
    pub last_telemetry_tick: i64,
    pub tick_nanos_accum: i64,
    pub interval_nanos_accum: i64,
    pub last_tick_nanos: i64,
    pub ticks_in_window: i64,
    pub chat_count: u64,
    pub joins: u64,
    pub quits: u64,
}

impl TelemetryState {
    pub fn debug(&self) -> bool {
        self.config.as_ref().map(|c| c.debug).unwrap_or(false)
    }
}

pub static STATE: Mutex<TelemetryState> = Mutex::new(TelemetryState {
    config: None,
    last_telemetry_tick: 0,
    tick_nanos_accum: 0,
    interval_nanos_accum: 0,
    last_tick_nanos: 0,
    ticks_in_window: 0,
    chat_count: 0,
    joins: 0,
    quits: 0,
});

static SENDER: OnceLock<Sender<(Config, String)>> = OnceLock::new();

/// Поставить телеметрию в очередь на отправку (не блокирует тик).
pub fn enqueue_send(cfg: Config, body: String) {
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = channel::<(Config, String)>();
        std::thread::Builder::new()
            .name("stardust-telemetry".to_string())
            .spawn(move || {
                while let Ok((cfg, body)) = rx.recv() {
                    let url = format!("{}/api/server/telemetry", cfg.auth_url);
                    match crate::http::post_json(
                        &url,
                        &cfg.server_token,
                        &body,
                        Duration::from_secs(10),
                    ) {
                        Ok(code) => {
                            if cfg.debug {
                                eprintln!("[stardust-core] telemetry sent: HTTP {code}");
                            }
                        }
                        Err(e) => {
                            eprintln!("[stardust-core] telemetry failed: {e}");
                        }
                    }
                }
            })
            .expect("spawn telemetry thread");
        tx
    });
    // Очередь без границ; при упавшем приёмнике просто роняем сообщение.
    let _ = sender.send((cfg, body));
}
