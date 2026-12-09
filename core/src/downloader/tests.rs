use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
use crate::ports::idgen::DeterministicIdGen;
use std::net::IpAddr;
use std::path::PathBuf;

fn setup(fake: FakeHttpClient, cdn_ip: &str) -> (Downloader, FakeFileSystem) {
    let resolver = FakeDnsResolver::new();
    resolver.add("cdn.example", vec![cdn_ip.parse::<IpAddr>().unwrap()]);
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["cdn.example".to_string()],
            allow_private_dev: false,
        },
        Arc::new(resolver),
    ));
    let fs = FakeFileSystem::new();
    let downloader = Downloader::new(
        backend,
        Arc::new(fs.clone()),
        Arc::new(ManualClock::new(0)),
        Arc::new(DeterministicIdGen::new(9)),
        Arc::new(DownloadPool::new(2)),
    );
    (downloader, fs)
}

fn full_content() -> Vec<u8> {
    let mut v = vec![b'A'; 60];
    v.extend(vec![b'B'; 40]);
    v
}

fn spec_for(url: &str, content: &[u8], max_bytes: u64) -> DownloadSpec {
    DownloadSpec {
        url: url.to_string(),
        dest_path: PathBuf::from("mods/file.jar"),
        expected: ExpectedHash::Blake3(blake3::hash(content).to_hex().to_string()),
        max_bytes,
    }
}

#[tokio::test]
async fn download_resumes_with_range() {
    let fake = FakeHttpClient::new();
    let first = vec![b'A'; 60];
    let rest = vec![b'B'; 40];
    fake.add_route_sequence_failing(
        "GET",
        "https://cdn.example/file.jar",
        vec![
            (200, vec![], vec![first.clone(), rest.clone()], Some(1)),
            (206, vec![], vec![rest.clone()], None),
        ],
    );
    let (dl, fs) = setup(fake.clone(), "93.184.216.34");
    let content = full_content();
    let outcome = dl
        .download(spec_for("https://cdn.example/file.jar", &content, 1_000_000), DownloadPriority::Sync, &|_| {})
        .await
        .unwrap();
    assert_eq!(outcome.bytes_written, 100);
    assert!(outcome.resumed, "вторая попытка должна продолжить по Range");
    assert_eq!(outcome.attempts, 2);
    assert_eq!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).unwrap(), content);
    let requests = fake.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("range") && v == "bytes=60-"),
        "Range-заголовок: {:?}",
        requests[1].headers
    );
    assert!(!fs.has_tmp_keys());
}

#[tokio::test]
async fn range_ignored_by_server_restarts_from_zero() {
    let fake = FakeHttpClient::new();
    let first = vec![b'A'; 60];
    fake.add_route_sequence_failing(
        "GET",
        "https://cdn.example/file.jar",
        vec![
            (200, vec![], vec![first, vec![b'B'; 40]], Some(1)),
            (200, vec![], vec![full_content()], None),
        ],
    );
    let (dl, fs) = setup(fake, "93.184.216.34");
    let content = full_content();
    let outcome = dl
        .download(spec_for("https://cdn.example/file.jar", &content, 1_000_000), DownloadPriority::Sync, &|_| {})
        .await
        .unwrap();
    assert!(!outcome.resumed);
    assert_eq!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).unwrap(), content);
    assert!(!fs.has_tmp_keys());
}

#[tokio::test]
async fn integrity_mismatch_deletes_temp_and_retries() {
    let fake = FakeHttpClient::new();
    fake.add_route_sequence(
        "GET",
        "https://cdn.example/file.jar",
        vec![
            (200, vec![], vec![vec![b'Z'; 100]]),
            (200, vec![], vec![full_content()]),
        ],
    );
    let (dl, fs) = setup(fake, "93.184.216.34");
    let content = full_content();
    let outcome = dl
        .download(spec_for("https://cdn.example/file.jar", &content, 1_000_000), DownloadPriority::Sync, &|_| {})
        .await
        .unwrap();
    assert_eq!(outcome.attempts, 2);
    assert_eq!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).unwrap(), content);
    assert!(!fs.has_tmp_keys(), "temp от битой попытки не должен остаться");
}

#[tokio::test]
async fn too_large_body_aborts_at_limit() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://cdn.example/file.jar",
        200,
        vec![],
        vec![vec![b'x'; 30], vec![b'x'; 30]],
    );
    let (dl, fs) = setup(fake, "93.184.216.34");
    let err = dl
        .download(spec_for("https://cdn.example/file.jar", &[b'x'; 60], 50), DownloadPriority::Sync, &|_| {})
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::NetworkPermanent);
    assert_eq!(err.code, "download.too_large");
    assert!(!fs.has_tmp_keys());
    assert!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).is_none());
}

#[tokio::test]
async fn download_blocked_when_host_resolves_private() {
    let fake = FakeHttpClient::new();
    fake.add_route("GET", "https://cdn.example/file.jar", 200, vec![], vec![b"x".to_vec()]);
    let (dl, _fs) = setup(fake.clone(), "10.0.0.5");
    let err = dl
        .download(spec_for("https://cdn.example/file.jar", b"x", 100), DownloadPriority::Sync, &|_| {})
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::NetworkPermanent);
    assert_eq!(err.code, "net.private_address");
    assert!(fake.requests().is_empty(), "запрос на private-хост не должен уйти");
}

#[tokio::test]
async fn cancel_leaves_no_temp_files() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://cdn.example/file.jar",
        200,
        vec![],
        vec![vec![b'A'; 30], vec![b'B'; 30], vec![b'C'; 40]],
    );
    let (dl, fs) = setup(fake, "93.184.216.34");
    let token = CancelToken::new();
    let token_in_progress = token.clone();
    let content = full_content();
    let err = dl
        .download_with_token(
            spec_for("https://cdn.example/file.jar", &content, 1_000_000),
            DownloadPriority::Sync,
            &move |_written| token_in_progress.cancel(),
            Some(token),
        )
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Cancelled);
    assert!(!fs.has_tmp_keys(), "после отмены не должно остаться .download-*: {:?}", fs.keys());
    assert!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn pool_grants_launch_before_background() {
    let pool = DownloadPool::new(1);
    let first = pool.acquire(DownloadPriority::Sync).await;
    let bg_pool = pool.clone();
    let bg_granted = Arc::new(AtomicBool::new(false));
    let bg_flag = bg_granted.clone();
    let bg_task = tokio::spawn(async move {
        let _permit = bg_pool.acquire(DownloadPriority::Background).await;
        bg_flag.store(true, Ordering::SeqCst);
    });
    let launch_pool = pool.clone();
    let launch_granted = Arc::new(AtomicBool::new(false));
    let launch_flag = launch_granted.clone();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let launch_task = tokio::spawn(async move {
        let _permit = launch_pool.acquire(DownloadPriority::Launch).await;
        launch_flag.store(true, Ordering::SeqCst);
        let _ = release_rx.await; // держим слот, пока тест не отпустит
    });
    // Детерминированно: сначала ждём, что ОБА waiter в очереди
    // (иначе Background мог получить слот единственным в очереди),
    // затем Launch держит слот до release-сигнала.
    for _ in 0..400 {
        if pool.waiters_len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(pool.waiters_len(), 2, "обе задачи должны стоять в очереди");
    assert!(!bg_granted.load(Ordering::SeqCst));
    assert!(!launch_granted.load(Ordering::SeqCst));
    drop(first);
    for _ in 0..400 {
        if launch_granted.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(launch_granted.load(Ordering::SeqCst), "Launch должен получить слот раньше Background");
    assert!(!bg_granted.load(Ordering::SeqCst), "Background не должен обогнать Launch");
    let _ = release_tx.send(());
    let _ = launch_task.await;
    let _ = bg_task.await;
    assert!(bg_granted.load(Ordering::SeqCst));
}
