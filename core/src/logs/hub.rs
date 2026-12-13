use super::*;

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

pub(super) fn rotated_path(path: &Path) -> PathBuf {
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
        let mapped_level = match record.level {
            LogLevelDomain::Trace => stardust_telemetry::LogLevel::Trace,
            LogLevelDomain::Debug => stardust_telemetry::LogLevel::Debug,
            LogLevelDomain::Info => stardust_telemetry::LogLevel::Info,
            LogLevelDomain::Warn => stardust_telemetry::LogLevel::Warn,
            LogLevelDomain::Error => stardust_telemetry::LogLevel::Error,
        };
        stardust_telemetry::capture_message(mapped_level, &record.target, &record.message);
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
