//! Лог-хаб ядра (design §10): ring-buffer в памяти + JSON-строки в файл,
//! единый поток источников core/game/installer, редакция секретов на входе.
//!
//! Файловый sink: append через порт `FileSystem`, ротация `core.log.1`
//! при `LOG_FILE_MAX_BYTES`. Если файл недоступен (read-only data_dir) —
//! fallback: записи остаются в памяти, а в ring пишется диагностическая
//! запись «log fallback: …» (никогда не молчаливый stdout-only режим).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;

pub const LOG_RING_CAPACITY: usize = 5000;
pub const LOG_FILE_MAX_BYTES: u64 = 10 * 1024 * 1024;
const MAX_QUERY_BYTES: usize = 512;
const CHANNEL_CAPACITY: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevelDomain {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogSourceDomain {
    Core,
    Game,
    Installer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRecordInput {
    pub level: LogLevelDomain,
    pub source: LogSourceDomain,
    pub target: String,
    pub message: String,
    pub operation_id: Option<String>,
    pub instance_key: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogRecord {
    pub seq: u64,
    pub timestamp_ms: i64,
    pub level: LogLevelDomain,
    pub source: LogSourceDomain,
    pub target: String,
    pub message: String,
    pub operation_id: Option<String>,
    pub instance_key: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogFilter {
    pub min_level: Option<LogLevelDomain>,
    pub source: Option<LogSourceDomain>,
    pub query: Option<String>,
    pub regex: bool,
}

#[derive(Debug, Clone)]
pub struct CompiledFilter {
    min_level: Option<LogLevelDomain>,
    source: Option<LogSourceDomain>,
    text_query_lower: Option<String>,
    regex: Option<regex::Regex>,
}

fn invalid_filter() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "logs.invalid_filter", false)
}

impl LogFilter {
    /// Валидирует длину запроса (≤512 байт) и компилирует regex
    /// (подмножество PCRE2 синтаксиса, дефолтные лимиты крейта `regex`)
    /// до подписки. Ошибка — `InvalidInput/logs.invalid_filter`,
    /// никогда не пустой результат/поток.
    pub fn compile(&self) -> Result<CompiledFilter> {
        if let Some(query) = &self.query {
            if query.len() > MAX_QUERY_BYTES {
                return Err(invalid_filter());
            }
        }
        let (text_query_lower, compiled_regex) = match &self.query {
            Some(query) if self.regex => {
                let re = regex::Regex::new(query).map_err(|_| invalid_filter())?;
                (None, Some(re))
            }
            Some(query) => (Some(query.to_lowercase()), None),
            None => (None, None),
        };
        Ok(CompiledFilter {
            min_level: self.min_level,
            source: self.source,
            text_query_lower,
            regex: compiled_regex,
        })
    }
}

impl CompiledFilter {
    pub fn matches(&self, record: &LogRecord) -> bool {
        if let Some(min_level) = self.min_level {
            if record.level < min_level {
                return false;
            }
        }
        if let Some(source) = self.source {
            if record.source != source {
                return false;
            }
        }
        if self.text_query_lower.is_some() || self.regex.is_some() {
            let haystack = format!("{}: {}", record.target, record.message);
            if let Some(re) = &self.regex {
                if !re.is_match(&haystack) {
                    return false;
                }
            } else if let Some(query) = &self.text_query_lower {
                if !haystack.to_lowercase().contains(query.as_str()) {
                    return false;
                }
            }
        }
        true
    }
}

// ---------- Редакция секретов ----------

fn find_ascii_ci(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() || from > haystack.len() - needle.len() {
        if from == 0 && haystack.len() == needle.len() {
            // fallthrough к общему пути ниже
        } else if from > haystack.len().saturating_sub(needle.len()) {
            return None;
        }
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
        .map(|pos| pos + from)
}

fn is_value_terminator(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t' | b'\n' | b'\r' | b'&' | b'"' | b'\'' | b'<' | b'>' | b';' | b','
    )
}

/// Заменяет значение после `key` (с пропуском указанных служебных слов,
/// напр. `Bearer` после `Authorization:`) на `[REDACTED]`.
fn redact_after_key(input: &str, key: &str, skip_words: &[&str]) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while let Some(found) = find_ascii_ci(bytes, key.as_bytes(), cursor) {
        let mut value_start = found + key.len();
        // Пробелы между ключом и значением.
        while value_start < bytes.len() && matches!(bytes[value_start], b' ' | b'\t') {
            value_start += 1;
        }
        // Служебные слова (Bearer) не трогаем.
        for word in skip_words {
            if bytes.len() >= value_start + word.len()
                && bytes[value_start..value_start + word.len()].eq_ignore_ascii_case(word.as_bytes())
            {
                let after = value_start + word.len();
                if after >= bytes.len() || is_value_terminator(bytes[after]) {
                    value_start = after;
                    while value_start < bytes.len() && matches!(bytes[value_start], b' ' | b'\t') {
                        value_start += 1;
                    }
                }
            }
        }
        let mut value_end = value_start;
        while value_end < bytes.len() && !is_value_terminator(bytes[value_end]) {
            value_end += 1;
        }
        out.push_str(&input[cursor..value_start]);
        if value_end > value_start {
            out.push_str("[REDACTED]");
        }
        cursor = value_end;
    }
    out.push_str(&input[cursor..]);
    out
}

/// Вырезает значения секретов: после `Authorization:` (с сохранением
/// схемы `Bearer`), после `Bearer `, `token=`, `access_token=`.
pub fn redact(message: &str) -> String {
    let step1 = redact_after_key(message, "Authorization:", &["Bearer"]);
    let step2 = redact_after_key(&step1, "Bearer", &[]);
    let step3 = redact_after_key(&step2, "access_token=", &[]);
    redact_after_key(&step3, "token=", &[])
}

// ---------- LogHub ----------

#[derive(Debug)]
struct HubInner {
    ring: VecDeque<LogRecord>,
    next_seq: u64,
    subscribers: Vec<(CompiledFilter, mpsc::Sender<LogRecord>)>,
    capacity: usize,
}

#[derive(Clone)]
pub struct LogHub {
    inner: Arc<Mutex<HubInner>>,
    clock: Arc<dyn Clock>,
    file_tx: Option<mpsc::Sender<String>>,
    file_fallback: Arc<AtomicBool>,
}

fn rotated_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".1");
    PathBuf::from(os)
}

fn record_memory(
    inner: &Arc<Mutex<HubInner>>,
    timestamp_ms: i64,
    input: LogRecordInput,
) -> LogRecord {
    let mut guard = inner.lock().expect("LogHub mutex отравлен");
    let seq = guard.next_seq;
    guard.next_seq += 1;
    let record = LogRecord {
        seq,
        timestamp_ms,
        level: input.level,
        source: input.source,
        target: input.target,
        message: input.message,
        operation_id: input.operation_id,
        instance_key: input.instance_key,
        session_id: input.session_id,
    };
    guard.ring.push_back(record.clone());
    while guard.ring.len() > guard.capacity {
        guard.ring.pop_front();
    }
    guard
        .subscribers
        .retain(|(filter, tx)| filter.matches(&record) && tx.try_send(record.clone()).is_ok());
    record
}

async fn writer_loop(
    fs: Arc<dyn FileSystem>,
    path: PathBuf,
    mut rx: mpsc::Receiver<String>,
    inner: Arc<Mutex<HubInner>>,
    clock: Arc<dyn Clock>,
    fallback: Arc<AtomicBool>,
    max_bytes: u64,
) {
    let mut sink_failed = false;
    let mut current_size: u64 = fs
        .metadata(&path)
        .await
        .ok()
        .flatten()
        .map(|m| m.size)
        .unwrap_or(0);

    let emit_fallback = |inner: &Arc<Mutex<HubInner>>, code: &str, path: &Path| {
        if fallback.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = record_memory(
            inner,
            clock.now_ms(),
            LogRecordInput {
                level: LogLevelDomain::Warn,
                source: LogSourceDomain::Core,
                target: "stardust::logs".to_string(),
                message: format!(
                    "log fallback: file sink unavailable ({code}), keeping logs in memory only; path={}",
                    path.display()
                ),
                operation_id: None,
                instance_key: None,
                session_id: None,
            },
        );
    };

    // Проба при старте: пустой append создаёт файл или честно падает.
    if let Err(err) = fs.append(&path, b"").await {
        sink_failed = true;
        emit_fallback(&inner, err.code, &path);
    }

    while let Some(line) = rx.recv().await {
        if sink_failed {
            continue;
        }
        let line_len = line.len() as u64;
        if current_size > 0 && current_size + line_len > max_bytes {
            match fs.rename(&path, &rotated_path(&path)).await {
                Ok(()) => current_size = 0,
                Err(err) => {
                    sink_failed = true;
                    emit_fallback(&inner, err.code, &path);
                    continue;
                }
            }
        }
        match fs.append(&path, line.as_bytes()).await {
            Ok(()) => current_size += line_len,
            Err(err) => {
                sink_failed = true;
                emit_fallback(&inner, err.code, &path);
            }
        }
    }
}

impl LogHub {
    pub fn new(clock: Arc<dyn Clock>, fs: Arc<dyn FileSystem>, log_path: PathBuf) -> Self {
        Self::with_limits(clock, fs, log_path, LOG_RING_CAPACITY, LOG_FILE_MAX_BYTES)
    }

    pub(crate) fn with_limits(
        clock: Arc<dyn Clock>,
        fs: Arc<dyn FileSystem>,
        log_path: PathBuf,
        ring_capacity: usize,
        file_max_bytes: u64,
    ) -> Self {
        let inner = Arc::new(Mutex::new(HubInner {
            ring: VecDeque::new(),
            next_seq: 1,
            subscribers: Vec::new(),
            capacity: ring_capacity.max(1),
        }));
        let fallback = Arc::new(AtomicBool::new(false));
        let file_tx = if tokio::runtime::Handle::try_current().is_ok() {
            let (tx, rx) = mpsc::channel::<String>(CHANNEL_CAPACITY);
            tokio::spawn(writer_loop(
                fs,
                log_path,
                rx,
                inner.clone(),
                clock.clone(),
                fallback.clone(),
                file_max_bytes,
            ));
            Some(tx)
        } else {
            None
        };
        Self {
            inner,
            clock,
            file_tx,
            file_fallback: fallback,
        }
    }

    /// Записывает событие: редакция секретов, seq от 1, ring + подписчики +
    /// (асинхронно) JSON-строка в файл. Никогда не паникует при недоступном sink.
    pub fn record(&self, input: LogRecordInput) {
        let mut input = input;
        input.message = redact(&input.message);
        let record = record_memory(&self.inner, self.clock.now_ms(), input);
        if let Some(tx) = &self.file_tx {
            if let Ok(line) = serde_json::to_string(&record) {
                let _ = tx.try_send(format!("{line}\n"));
            }
        }
    }

    pub fn subscribe(
        &self,
        filter: CompiledFilter,
        cursor_seq: u64,
    ) -> mpsc::Receiver<LogRecord> {
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        {
            let mut guard = self.inner.lock().expect("LogHub mutex отравлен");
            let replay: Vec<LogRecord> = guard
                .ring
                .iter()
                .filter(|r| filter.matches(r) && (cursor_seq == 0 || r.seq > cursor_seq))
                .cloned()
                .collect();
            guard.subscribers.push((filter, tx.clone()));
            drop(guard);
            for record in replay {
                let _ = tx.try_send(record);
            }
        }
        rx
    }

    /// Совпавшие записи в порядке seq; `limit=0` — все, иначе последние `limit`.
    pub fn snapshot(&self, filter: &CompiledFilter, limit: usize) -> Vec<LogRecord> {
        let guard = self.inner.lock().expect("LogHub mutex отравлен");
        let mut out: Vec<LogRecord> = guard
            .ring
            .iter()
            .filter(|r| filter.matches(r))
            .cloned()
            .collect();
        if limit > 0 && out.len() > limit {
            out.drain(..out.len() - limit);
        }
        out
    }

    pub fn file_fallback_active(&self) -> bool {
        self.file_fallback.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::FakeFileSystem;

    fn input(message: &str) -> LogRecordInput {
        LogRecordInput {
            level: LogLevelDomain::Info,
            source: LogSourceDomain::Core,
            target: "test".to_string(),
            message: message.to_string(),
            operation_id: None,
            instance_key: None,
            session_id: None,
        }
    }

    fn test_hub(fs: Arc<dyn FileSystem>) -> LogHub {
        LogHub::new(
            Arc::new(ManualClock::new(1_000)),
            fs,
            PathBuf::from("logs/core.log"),
        )
    }

    async fn wait_until<F: FnMut() -> bool>(mut check: F) -> bool {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if check() {
                return true;
            }
            if tokio::time::Instant::now() > deadline {
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    #[test]
    fn redact_strips_bearer_and_token_params() {
        let out = redact("Authorization: Bearer abc.def token=xyz123 http://h/?access_token=q");
        assert!(!out.contains("abc.def"), "токен Bearer не вырезан: {out}");
        assert!(!out.contains("xyz123"), "token= не вырезан: {out}");
        assert!(!out.contains("q="), "access_token= не вырезан: {out}");
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn redact_keeps_plain_text_unchanged() {
        assert_eq!(redact("hello world, sync done"), "hello world, sync done");
    }

    #[test]
    fn compile_rejects_overlong_query() {
        let filter = LogFilter {
            query: Some("a".repeat(513)),
            ..Default::default()
        };
        let err = filter.compile().unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput);
        assert_eq!(err.code, "logs.invalid_filter");
    }

    #[tokio::test]
    async fn record_assigns_seq_from_one_and_snapshot_limit() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let hub = test_hub(fs);
        hub.record(input("one"));
        hub.record(input("two"));
        hub.record(input("three"));
        let filter = LogFilter::default().compile().unwrap();
        let all = hub.snapshot(&filter, 0);
        assert_eq!(
            all.iter().map(|r| r.seq).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        let last_two = hub.snapshot(&filter, 2);
        assert_eq!(
            last_two.iter().map(|r| r.seq).collect::<Vec<_>>(),
            vec![2, 3]
        );
    }

    #[tokio::test]
    async fn subscribe_replays_from_cursor() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let hub = test_hub(fs);
        hub.record(input("one"));
        hub.record(input("two"));
        hub.record(input("three"));
        let filter = LogFilter::default().compile().unwrap();
        let mut rx = hub.subscribe(filter, 1);
        assert_eq!(rx.recv().await.unwrap().message, "two");
        assert_eq!(rx.recv().await.unwrap().message, "three");
        hub.record(input("four"));
        assert_eq!(rx.recv().await.unwrap().message, "four");
    }

    #[tokio::test]
    async fn ring_evicts_oldest_beyond_capacity() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let hub = LogHub::with_limits(
            Arc::new(ManualClock::new(0)),
            fs,
            PathBuf::from("logs/core.log"),
            3,
            LOG_FILE_MAX_BYTES,
        );
        for i in 0..5 {
            hub.record(input(&format!("m{i}")));
        }
        let filter = LogFilter::default().compile().unwrap();
        let snapshot = hub.snapshot(&filter, 0);
        assert_eq!(
            snapshot.iter().map(|r| r.seq).collect::<Vec<_>>(),
            vec![3, 4, 5]
        );
    }

    #[tokio::test]
    async fn fallback_when_file_sink_readonly_keeps_memory_working() {
        let fake = FakeFileSystem::new();
        fake.set_read_only(true);
        let fs: Arc<dyn FileSystem> = Arc::new(fake);
        let hub = test_hub(fs);
        hub.record(input("before fallback check"));

        let filter = LogFilter::default().compile().unwrap();
        let hub_for_wait = hub.clone();
        let found = wait_until(|| {
            hub_for_wait
                .snapshot(&filter, 0)
                .iter()
                .any(|r| r.message.contains("log fallback"))
        })
        .await;
        assert!(found, "fallback-диагностика не появилась в ring");
        assert!(hub.file_fallback_active());
        let snapshot = hub.snapshot(&filter, 0);
        assert!(
            snapshot.iter().any(|r| r.message == "before fallback check"),
            "запись потеряна при read-only sink: {snapshot:?}"
        );
    }

    #[tokio::test]
    async fn rotation_creates_core_log_1_and_trims_current() {
        let fake = FakeFileSystem::new();
        let fs: Arc<dyn FileSystem> = Arc::new(fake.clone());
        let path = PathBuf::from("logs/core.log");
        let hub = LogHub::with_limits(
            Arc::new(ManualClock::new(0)),
            fs,
            path.clone(),
            LOG_RING_CAPACITY,
            300,
        );
        for i in 0..12 {
            hub.record(input(&format!("rotation-fill-{i}-xxxxxxxxxxxxxxxxxxxx")));
        }
        let rotated = rotated_path(&path);
        let fake_for_wait = fake.clone();
        let path_for_wait = path.clone();
        let rotated_for_wait = rotated.clone();
        let done = wait_until(|| {
            fake_for_wait.file_bytes(&rotated_for_wait).is_some()
                && fake_for_wait
                    .file_bytes(&path_for_wait)
                    .map(|b| (b.len() as u64) <= 300)
                    .unwrap_or(false)
        })
        .await;
        assert!(done, "ротация не сработала: keys={:?}", fake.keys());
    }
}
