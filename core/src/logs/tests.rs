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
