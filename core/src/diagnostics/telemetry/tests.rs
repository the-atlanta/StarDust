use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeHttpClient, InMemoryLocalStore};

fn setup(fake: FakeHttpClient, mode: TelemetryMode) -> (TelemetryUploader, Arc<ManualClock>) {
    let resolver = FakeDnsResolver::new();
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(resolver),
    ));
    let clock = Arc::new(ManualClock::new(10_000));
    let uploader = TelemetryUploader::with_uplink(
        Arc::new(InMemoryLocalStore::new()),
        backend,
        clock.clone(),
        "http://127.0.0.1:8080".to_string(),
        mode,
    );
    (uploader, clock)
}

#[tokio::test(flavor = "multi_thread")]
async fn parallel_enqueue_seq_unique_and_monotonic() {
    let (uploader, _clock) = setup(FakeHttpClient::new(), TelemetryMode::New);
    let uploader = Arc::new(uploader);
    let mut tasks = Vec::new();
    for i in 0..50 {
        let up = uploader.clone();
        tasks.push(tokio::spawn(async move {
            up.enqueue("srv1", "metric", serde_json::json!({"i": i})).await.unwrap()
        }));
    }
    let mut seqs = Vec::new();
    for task in tasks {
        seqs.push(task.await.unwrap());
    }
    seqs.sort_unstable();
    assert_eq!(seqs, (1..=50).collect::<Vec<u64>>(), "seq уникальны и без дырок 1..=50");
    assert_eq!(uploader.queue_len().await.unwrap(), 50);
}

#[tokio::test]
async fn drain_retryable_500_then_succeeds_and_server_id_present() {
    let fake = FakeHttpClient::new();
    fake.add_route_sequence(
        "POST",
        "http://127.0.0.1:8080/telemetry/events",
        vec![
            (500, vec![], vec![b"boom".to_vec()]),
            (200, vec![], vec![br#"{"ok":true}"#.to_vec()]),
        ],
    );
    let (uploader, clock) = setup(fake.clone(), TelemetryMode::New);
    uploader.enqueue("srv1", "session", serde_json::json!({"duration_s": 5})).await.unwrap();
    uploader.enqueue("srv1", "metric", serde_json::json!({})).await.unwrap();

    let first = uploader.drain().await.unwrap();
    assert_eq!(first, 0, "500 — ничего не доставлено");
    assert_eq!(uploader.queue_len().await.unwrap(), 2, "retryable — события остаются");

    clock.advance_ms(61_000); // backoff 1m прошёл
    let second = uploader.drain().await.unwrap();
    assert_eq!(second, 2);
    assert_eq!(uploader.queue_len().await.unwrap(), 0);

    let bodies: Vec<String> = fake
        .requests()
        .iter()
        .filter(|r| r.url.contains("telemetry/events"))
        .map(|r| String::from_utf8_lossy(&r.body).into_owned())
        .collect();
    assert_eq!(bodies.len(), 2);
    assert!(bodies[1].contains("\"server_id\":\"srv1\""), "server_id в событии: {}", bodies[1]);
    assert!(bodies[1].contains("\"seq\":1"));
}

#[tokio::test]
async fn drain_permanent_400_drops_without_retry_loop() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/telemetry/events",
        400,
        vec![],
        vec![b"bad".to_vec()],
    );
    let (uploader, _clock) = setup(fake.clone(), TelemetryMode::New);
    uploader.enqueue("srv1", "metric", serde_json::json!({})).await.unwrap();
    let sent = uploader.drain().await.unwrap();
    assert_eq!(sent, 0);
    assert_eq!(uploader.queue_len().await.unwrap(), 0, "400 — permanent drop, не вечный retry");
    let count = fake.requests().len();
    let _ = uploader.drain().await.unwrap();
    assert_eq!(fake.requests().len(), count, "повторный drain ничего не шлёт");
}

#[tokio::test]
async fn legacy_mode_drops_with_no_endpoint() {
    let fake = FakeHttpClient::new();
    let (uploader, _clock) = setup(fake.clone(), TelemetryMode::Legacy);
    uploader.enqueue("srv1", "metric", serde_json::json!({})).await.unwrap();
    assert_eq!(uploader.drain().await.unwrap(), 0);
    assert_eq!(uploader.queue_len().await.unwrap(), 0);
    assert!(fake.requests().is_empty(), "legacy не дёргает несуществующий эндпоинт");
}
