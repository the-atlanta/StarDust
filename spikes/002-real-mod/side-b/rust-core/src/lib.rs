//! stardust-core: серверное ядро модa StarDust на Rust→JVM (rcj).
//!
//! Граница с Java-шимом — плоские no_mangle extern "C" функции
//! (org.rustlang.runtime.symbols.<name>.<name>(...) на стороне Java).
//! Строки пересекают границу как &str (Java: Utf8View.fromJavaString).
//!
//! Сабсет повторяет серверную часть stardust-mod (сторона A):
//!   - конфиг stardust-server.properties (тот же файл, те же ключи);
//!   - join/quit/chat события (счётчики + лог);
//!   - каждые 300 тиков — телеметрия POST {auth-url}/api/server/telemetry
//!     {"players":[...],"tps":x,"mspt":y} с Authorization: Bearer <token>;
//!   - формулы mspt/tps идентичны fallback-ветке StardustMod.onServerTick.

#![feature(extern_types)]

mod config;
mod http;
mod json;
mod state;

use state::STATE;

/// Инициализация: загрузить конфиг из <config_dir>/stardust-server.properties.
/// Возвращает 0 при успехе, отрицательный код при ошибке (мод продолжает работать).
#[unsafe(no_mangle)]
pub extern "C" fn stardust_init(config_dir: &str) -> i32 {
    let dir = config_dir.to_string();
    match config::Config::load(&dir) {
        Ok(cfg) => {
            eprintln!(
                "[stardust-core] config loaded: auth_url={}, refresh={}s, debug={}, token_len={}",
                cfg.auth_url,
                cfg.refresh_seconds,
                cfg.debug,
                cfg.server_token.len()
            );
            let mut st = STATE.lock().unwrap();
            st.config = Some(cfg);
            st.last_telemetry_tick = 0;
            st.tick_nanos_accum = 0;
            st.interval_nanos_accum = 0;
            st.last_tick_nanos = 0;
            st.ticks_in_window = 0;
            st.chat_count = 0;
            st.joins = 0;
            st.quits = 0;
            0
        }
        Err(e) => {
            eprintln!("[stardust-core] config load failed: {e}");
            -1
        }
    }
}

/// Игрок вошёл (PlayerLoggedInEvent). name/uuid — из GameProfile.
#[unsafe(no_mangle)]
pub extern "C" fn stardust_on_player_join(name: &str, uuid: &str) {
    let mut st = STATE.lock().unwrap();
    st.joins += 1;
    if st.debug() {
        eprintln!("[stardust-core] join: {name} ({uuid}), total={}", st.joins);
    }
}

/// Игрок вышел (PlayerLoggedOutEvent).
#[unsafe(no_mangle)]
pub extern "C" fn stardust_on_player_quit(name: &str, uuid: &str) {
    let mut st = STATE.lock().unwrap();
    st.quits += 1;
    if st.debug() {
        eprintln!("[stardust-core] quit: {name} ({uuid}), total={}", st.quits);
    }
}

/// Чат-листенер (ServerChatEvent до cancel): считаем сообщения.
#[unsafe(no_mangle)]
pub extern "C" fn stardust_on_chat(name: &str, raw: &str) {
    let mut st = STATE.lock().unwrap();
    st.chat_count = st.chat_count.wrapping_add(1);
    if st.debug() {
        eprintln!("[stardust-core] chat #{0}: <{1}> {2}", st.chat_count, name, raw);
    }
}

/// Тик сервера (ServerTickEvent.Post). players_csv — CSV ников онлайн-игроков.
/// Каждые 300 тиков — собрать телеметрию и отправить асинхронно (как A).
#[unsafe(no_mangle)]
pub extern "C" fn stardust_on_tick(tick_count: i64, now_nanos: i64, players_csv: &str) {
    let send = {
        let mut st = STATE.lock().unwrap();
        if st.config.is_none() {
            return;
        }
        if st.last_tick_nanos != 0 {
            let delta = now_nanos - st.last_tick_nanos;
            st.tick_nanos_accum += delta;
            st.interval_nanos_accum += delta;
        }
        st.last_tick_nanos = now_nanos;
        st.ticks_in_window += 1;
        if tick_count - st.last_telemetry_tick < 300 {
            return;
        }
        st.last_telemetry_tick = tick_count;
        if st.ticks_in_window > 1 {
            let mspt = (st.tick_nanos_accum as f64 / st.ticks_in_window as f64) / 1_000_000.0;
            let tps = (1_000_000_000.0
                / (st.interval_nanos_accum / st.ticks_in_window).max(1) as f64)
                .min(20.0);
            let players: Vec<String> = if players_csv.is_empty() {
                Vec::new()
            } else {
                players_csv.split(',').map(|s| s.to_string()).collect()
            };
            let body = json::telemetry_json(&players, tps, mspt);
            st.tick_nanos_accum = 0;
            st.interval_nanos_accum = 0;
            st.ticks_in_window = 0;
            st.last_tick_nanos = now_nanos;
            let cfg = st.config.clone().unwrap();
            if cfg.debug {
                eprintln!(
                    "[stardust-core] telemetry: players={:?}, tps={tps:.1}, mspt={mspt:.2}",
                    players
                );
            }
            Some((cfg, body))
        } else {
            None
        }
    };
    if let Some((cfg, body)) = send {
        state::enqueue_send(cfg, body);
    }
}
