//! Диагноз последнего завершения ядра: переживающая смерть запись в
//! data_dir (причина/сигнал, время, хвост лога, версия). Пишется
//! panic-hook'ом и signal-обработчиком синхронно (std::fs) — успевает
//! даже когда tokio-рантайм уже мёртв. Клиент при недоступности ядра
//! показывает этот файл как крайний случай локального чтения; всё
//! остальное — только через RPC.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::logs::{LogFilter, LogHub};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastExitInfo {
    pub reason: String,
    pub signal: Option<String>,
    pub at_ms: i64,
    pub core_version: String,
    pub log_tail: Vec<String>,
}

pub fn last_exit_path(root: &Path) -> PathBuf {
    root.join("diagnostics").join("last-exit.json")
}

pub const LAST_EXIT_TAIL_LIMIT: usize = 200;

/// Хвост для диагноза: сначала ring-buffer Hub (включая trace-записи
/// слоя форварда), строки вида `[LEVEL] target: message`; если ring
/// пуст (смерть до старта хаба) — последние строки файлового лога.
pub fn tail_from_hub(hub: &LogHub, root: &Path, limit: usize) -> Vec<String> {
    let compiled = match LogFilter::default().compile() {
        Ok(filter) => filter,
        Err(_) => return Vec::new(),
    };
    let ring: Vec<String> = hub
        .snapshot(&compiled, limit)
        .iter()
        .map(|record| format!("[{:?}] {}: {}", record.level, record.target, record.message))
        .collect();
    if !ring.is_empty() {
        return ring;
    }
    let log_path = root.join("logs").join("core.log");
    let Ok(text) = std::fs::read_to_string(&log_path) else {
        return Vec::new();
    };
    let tail: Vec<String> = text.lines().rev().take(limit).map(str::to_string).collect();
    tail.into_iter().rev().collect()
}

/// Синхронная запись (без await) — пригодна для panic-hook.
pub fn write_sync(root: &Path, info: &LastExitInfo) {
    let path = last_exit_path(root);
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(payload) = serde_json::to_string_pretty(info) else { return };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, payload.as_bytes()).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

pub fn read(root: &Path) -> Option<LastExitInfo> {
    let bytes = std::fs::read(last_exit_path(root)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Установка panic-hook: пишет диагноз и вызывает предыдущий хук
/// (default-вывод в stderr сохраняется).
pub fn install_panic_hook(root: PathBuf, hub: std::sync::Arc<LogHub>) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let reason = if let Some(text) = info.payload().downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            "panic (non-string payload)".to_string()
        };
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let wall = crate::ports::clock::SystemClock;
        use crate::ports::clock::Clock as _;
        write_sync(
            &root,
            &LastExitInfo {
                reason: format!("panic: {reason} at {location}"),
                signal: None,
                at_ms: wall.now_ms(),
                core_version: crate::CORE_VERSION.to_string(),
                log_tail: tail_from_hub(&hub, &root, LAST_EXIT_TAIL_LIMIT),
            },
        );
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::{LogLevelDomain, LogRecordInput, LogSourceDomain};
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::FakeFileSystem;
    use crate::ports::{Clock as _, FileSystem as _};
    use std::sync::Arc;

    #[test]
    fn write_and_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("stardust-last-exit-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let info = LastExitInfo {
            reason: "panic: boom at x.rs:1:1".to_string(),
            signal: None,
            at_ms: 12345,
            core_version: "0.1.0".to_string(),
            log_tail: vec!["line one".to_string(), "line two".to_string()],
        };
        write_sync(&dir, &info);
        let back = read(&dir).expect("диагноз читается после смерти");
        assert_eq!(back, info);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tail_from_hub_takes_recent_messages() {
        let fs = FakeFileSystem::new();
        let fs_dyn: Arc<dyn crate::ports::FileSystem> = Arc::new(fs);
        let _ = fs_dyn;
        let hub = LogHub::new(
            Arc::new(ManualClock::new(0)),
            Arc::new(FakeFileSystem::new()),
            PathBuf::from("core.log"),
        );
        for i in 0..5 {
            hub.record(LogRecordInput {
                level: LogLevelDomain::Info,
                source: LogSourceDomain::Core,
                target: "test".to_string(),
                message: format!("msg-{i}"),
                operation_id: None,
                instance_key: None,
                session_id: None,
            });
        }
        let root = PathBuf::from("/tmp/stardust-last-exit-tail-test");
        let tail = tail_from_hub(&hub, &root, 3);
        assert_eq!(tail.len(), 3);
        assert!(tail[0].contains("msg-2") && tail[2].contains("msg-4"), "формат с уровнем: {tail:?}");
        assert!(tail.iter().all(|line| line.starts_with('[')), "префикс уровня: {tail:?}");
        let _ = ManualClock::new(0).now_ms();
    }
}
