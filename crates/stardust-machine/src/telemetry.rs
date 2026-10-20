//! Телеметрия с первого коммита (SPEC §2.13): JSON-строки с `rss_mb`
//! из /proc/self. Trace-уровень; каждое утверждение о производительности —
//! строкой из лога, не вайбом.
//!
//! Каждая строка — самостоятельный JSON-объект (JSONL): журналируется
//! append'ом, читается jq/grep без парсера.

use std::io::{self, Write};

use serde_json::{json, Value};

use crate::clock::Clock;

/// Имя файла телеметрии в data-dir.
pub const TELEMETRY_FILE: &str = "telemetry.jsonl";

/// Текущий RSS процесса в мегабайтах (MiB, 1024-основа) из /proc/self/statm.
///
/// statm: поле 2 (resident) в страницах. None на не-Linux или при отказе
/// чтения — телеметрия обязана быть честной: лучше null, чем выдумка.
pub fn rss_mb() -> Option<f64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let resident_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    let page_size = 4096u64; // x86_64 Linux; потолок точности M0-замеров
    Some(resident_pages as f64 * page_size as f64 / (1024.0 * 1024.0))
}

/// Одна строка телеметрии. Сериализуется строго в JSONL.
pub fn event_line(clock: &dyn Clock, event: &str, extra: Value) -> String {
    let mut map = serde_json::Map::with_capacity(5);
    map.insert("ts_ms".to_string(), json!(clock.now_ms()));
    map.insert("event".to_string(), json!(event));
    match rss_mb() {
        Some(mb) => map.insert("rss_mb".to_string(), json!((mb * 100.0).round() / 100.0)),
        None => map.insert("rss_mb".to_string(), Value::Null),
    };
    if let Value::Object(extra_map) = extra {
        map.extend(extra_map);
    }
    // Уверенно: Object всегда сериализуется; to_string на Map не падает.
    Value::Object(map).to_string()
}

/// Trace-синк: append JSONL-строки в файл + опционально stderr.
pub struct Trace {
    file: std::fs::File,
}

impl Trace {
    /// Открыть (создать) файл телеметрии в `dir`.
    pub fn open(dir: &std::path::Path) -> io::Result<Trace> {
        std::fs::create_dir_all(dir)?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(TELEMETRY_FILE))?;
        Ok(Trace { file })
    }

    /// Записать событие (JSONL-строка, fsync не делаем: trace-уровень,
    /// не журнал корректности).
    pub fn emit(&mut self, clock: &dyn Clock, event: &str, extra: Value) -> io::Result<()> {
        let line = event_line(clock, event, extra);
        self.file.write_all(line.as_bytes())?;
        self.file.write_all(b"\n")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::test_seams::TestClock;

    #[test]
    fn rss_mb_is_positive_on_linux() {
        let mb = rss_mb().expect("на Linux /proc/self/statm читается");
        assert!(mb > 0.5, "тест-процесс точно больше 0.5 МБ, получено {mb}");
        assert!(mb < 4096.0, "тест-процесс точно меньше 4 ГБ, получено {mb}");
    }

    #[test]
    fn event_line_is_valid_jsonl() {
        let clock = TestClock::at(42);
        let line = event_line(&clock, "boot", json!({"axis": "auth", "coord": "Unauthenticated"}));
        let parsed: Value = serde_json::from_str(&line).expect("строка — валидный JSON");
        assert_eq!(parsed["ts_ms"], 42);
        assert_eq!(parsed["event"], "boot");
        assert_eq!(parsed["axis"], "auth");
        assert!(parsed["rss_mb"].is_number() || parsed["rss_mb"].is_null());
        assert!(!line.contains('\n'), "JSONL: одна строка = одно событие");
    }
}
