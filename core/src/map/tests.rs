use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
use crate::settings::{Settings, SettingsActor, SettingsPatchDomain};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn settings_with(map_url: Option<String>) -> Settings {
    Settings {
        map_url,
        ..Default::default()
    }
}

#[test]
fn effective_upstream_defaults_and_overrides() {
    assert_eq!(
        effective_upstream(&settings_with(None)).unwrap(),
        DEFAULT_MAP_URL
    );
    assert_eq!(
        effective_upstream(&settings_with(Some("https://example.com/map/".into()))).unwrap(),
        "https://example.com/map"
    );
    assert_eq!(
        effective_upstream(&settings_with(Some("  ".into()))),
        Err(MAP_NOT_CONFIGURED)
    );
    assert_eq!(
        effective_upstream(&settings_with(Some("ftp://x".into()))),
        Err(MAP_UPSTREAM_INVALID)
    );
    assert_eq!(
        effective_upstream(&settings_with(Some("::not a url".into()))),
        Err(MAP_UPSTREAM_INVALID)
    );
}

#[test]
fn normalize_rejects_traversal_including_encoded() {
    assert_eq!(normalize_map_path("").unwrap(), "/");
    assert_eq!(normalize_map_path("/tiles/a.png").unwrap(), "/tiles/a.png");
    assert!(normalize_map_path("/../secret").is_err());
    assert!(normalize_map_path("/tiles/../../secret").is_err());
    assert!(normalize_map_path("/%2e%2e/secret").is_err());
    assert!(normalize_map_path("/%2E%2E%2fsecret").is_err());
    assert!(normalize_map_path("/tiles\\..\\secret").is_err());
    assert!(normalize_map_path("relative/path").is_err());
}

fn test_backend(fake: FakeHttpClient) -> Arc<BackendClient> {
    let resolver = FakeDnsResolver::new();
    resolver.add("map.example", vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
    Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["map.example".to_string()],
            allow_private_dev: false,
        },
        Arc::new(resolver),
    ))
}

async fn test_settings(map_url: Option<String>) -> SettingsActor {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let fs = Arc::new(FakeFileSystem::new());
    let actor = SettingsActor::spawn(fs, PathBuf::from(format!("map-test-{n}.json")));
    if let Some(url) = map_url {
        actor
            .patch(SettingsPatchDomain {
                map_url: Some(url),
                ..Default::default()
            })
            .await
            .expect("patch settings");
    }
    actor
}

async fn http_get(port: u16, target: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect proxy");
    let req = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: image/png\r\n\r\n");
    stream.write_all(req.as_bytes()).await.expect("write");
    let mut out = Vec::new();
    stream.read_to_end(&mut out).await.expect("read");
    String::from_utf8_lossy(&out).into_owned()
}

#[tokio::test]
async fn proxy_forwards_tiles_and_preserves_headers() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://map.example/tiles/a.png",
        200,
        vec![
            ("content-type".to_string(), "image/png".to_string()),
            ("cache-control".to_string(), "max-age=3600".to_string()),
        ],
        vec![b"PNG-BYTES".to_vec()],
    );
    let settings = test_settings(Some("https://map.example".into())).await;
    let proxy = MapProxy::new(test_backend(fake), settings);
    let facts = proxy.endpoint().await;
    assert!(facts.enabled, "endpoint: enabled, reason={}", facts.unavailable_reason);
    assert!(facts.proxy_url.starts_with("http://127.0.0.1:"), "{}", facts.proxy_url);
    assert!(facts.proxy_url.ends_with("/map/"), "{}", facts.proxy_url);
    let port: u16 = facts
        .proxy_url
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .trim_end_matches("/map/")
        .parse()
        .unwrap();

    let resp = http_get(port, "/map/tiles/a.png?x=1").await;
    assert!(resp.starts_with("HTTP/1.1 200"), "status: {resp}");
    assert!(resp.contains("content-type: image/png"), "content-type passthrough: {resp}");
    assert!(resp.contains("cache-control: max-age=3600"), "cache passthrough: {resp}");
    assert!(resp.contains("PNG-BYTES"), "body: {resp}");

    let traversal = http_get(port, "/map/../secret").await;
    assert!(traversal.starts_with("HTTP/1.1 400"), "traversal: {traversal}");

    let outside = http_get(port, "/other/tiles/a.png").await;
    assert!(outside.starts_with("HTTP/1.1 404"), "outside /map: {outside}");
}

#[tokio::test]
async fn disabled_when_upstream_blanked_in_settings() {
    let settings = test_settings(Some(String::new())).await;
    let proxy = MapProxy::new(test_backend(FakeHttpClient::new()), settings);
    let facts = proxy.endpoint().await;
    assert!(!facts.enabled);
    assert!(facts.proxy_url.is_empty());
    assert_eq!(facts.unavailable_reason, MAP_NOT_CONFIGURED);
}
