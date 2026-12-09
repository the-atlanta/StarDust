use super::*;
use crate::ports::clock::Clock;
use futures_util::StreamExt;
use std::path::PathBuf;

#[tokio::test]
async fn fake_fs_write_read_rename_roundtrip() {
    let fs = FakeFileSystem::new();
    let a = PathBuf::from("/data/a.txt");
    let b = PathBuf::from("/data/b.txt");
    assert!(!fs.exists(&a).await);
    fs.write_atomic(&a, b"hello", 0o600).await.unwrap();
    assert!(fs.exists(&a).await);
    assert_eq!(fs.read(&a).await.unwrap(), b"hello");
    fs.rename(&a, &b).await.unwrap();
    assert!(!fs.exists(&a).await);
    assert_eq!(fs.read(&b).await.unwrap(), b"hello");
    assert!(!fs.has_tmp_keys());
}

#[tokio::test]
async fn manual_clock_sleep_advances_virtual_time_exactly() {
    let clock = ManualClock::new(1_000);
    assert_eq!(clock.now_ms(), 1_000);
    clock.sleep(std::time::Duration::from_secs(5)).await;
    assert_eq!(clock.now_ms(), 6_000);
}

#[tokio::test]
async fn fake_http_streams_chunks_and_records_request() {
    let http = FakeHttpClient::new();
    http.add_route(
        "GET",
        "http://x.test/",
        200,
        vec![("content-type".into(), "text/plain".into())],
        vec![b"ab".to_vec(), b"cd".to_vec()],
    );
    let resp = http
        .execute_once(HttpRequest {
            method: "GET".into(),
            url: "http://x.test/file".into(),
            headers: vec![("accept".into(), "*/*".into())],
            body: None,
        })
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    let mut body = resp.body;
    let mut all = Vec::new();
    while let Some(chunk) = body.next().await {
        all.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(all, b"abcd");
    let requests = http.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, "http://x.test/file");
}
