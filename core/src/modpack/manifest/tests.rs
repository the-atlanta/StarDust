use super::*;
use std::path::PathBuf;

use crate::backend::AllowlistPolicy;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};

struct StubToken(Option<String>, bool);

#[async_trait]
impl ManifestTokenSource for StubToken {
    async fn launcher_token(&self) -> Result<Option<String>> {
        if self.1 {
            Err(DomainError::new(ErrorKind::NetworkTransient, "net.down", true))
        } else {
            Ok(self.0.clone())
        }
    }
}

fn key() -> InstanceKey {
    InstanceKey {
        server_id: "srv1".to_string(),
        build_key: "buildA".to_string(),
        loader: "fabric".to_string(),
    }
}

fn manifest_json(etag_body: bool) -> Vec<u8> {
    let _ = etag_body;
    br#"{"server_id":"srv1","channel":"stable","build_key":"buildA","build_name":"Pack","mc_version":"1.21.1","loader":"fabric","files":[{"mod_id":"sodium","path":"mods/sodium.jar","size":10,"blake3":"abc123","side":"client","optional":true,"enabled_by_default":true,"overwrite":true}],"profiles":[],"cdn_hosts":["cdn.example"],"external_mod_policy":"audit_only"}"#.to_vec()
}

fn fetcher(
    fake: FakeHttpClient,
    fs: Arc<FakeFileSystem>,
    clock: Arc<ManualClock>,
    token: Option<&str>,
    token_fails: bool,
    mode: ManifestApiMode,
) -> ManifestFetcher {
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["cdn.example".to_string(), "127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ));
    ManifestFetcher::new(
        backend,
        fs,
        DataPaths::new(PathBuf::from("data")),
        clock,
        "http://127.0.0.1:8080".to_string(),
        Arc::new(StubToken(token.map(|s| s.to_string()), token_fails)),
        mode,
    )
}

#[test]
fn parse_ignores_unknown_fields_and_other_loader() {
    let manifest = parse_manifest(
        br#"{"server_id":"s","channel":"stable","build_key":"b","loader":"quilt","unknown_field":42,"files":[{"mod_id":"m","path":"mods/m.jar","sha1":"deadbeef","side":"both","unknown":1}]}"#,
    )
    .unwrap();
    assert_eq!(manifest.loader, LoaderKindDomain::Other("quilt".to_string()));
    assert_eq!(manifest.external_mod_policy, ExternalModPolicy::AuditOnly);
}

#[test]
fn parse_missing_hash_and_bad_json_errors() {
    let err = parse_manifest(
        br#"{"files":[{"mod_id":"m","path":"mods/m.jar","side":"both"}]}"#,
    )
    .unwrap_err();
    assert_eq!(err.code, "manifest.missing_hash");
    let err = parse_manifest(b"{not json").unwrap_err();
    assert_eq!(err.code, "manifest.parse");
}

#[tokio::test]
async fn second_fetch_with_etag_sends_conditional_request() {
    let fake = FakeHttpClient::new();
    fake.add_route_sequence(
        "GET",
        "http://127.0.0.1:8080/manifest",
        vec![
            (
                200,
                vec![("etag".to_string(), "W/\"v1\"".to_string())],
                vec![manifest_json(false)],
            ),
            (304, vec![], vec![]),
        ],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let clock = Arc::new(ManualClock::new(1_000));
    let fetcher = fetcher(fake.clone(), fs, clock.clone(), Some("tok"), false, ManifestApiMode::New);

    let first = fetcher.fetch(&key(), "stable").await.unwrap();
    assert_eq!(first.source, ManifestSource::Fresh);
    clock.advance_ms(60_000);
    let second = fetcher.fetch(&key(), "stable").await.unwrap();
    assert_eq!(second.source, ManifestSource::Fresh);
    assert_eq!(second.cache_age_ms, 0, "304 обновляет fetched_at_ms");

    let requests = fake.requests();
    assert_eq!(requests.len(), 2, "1 полный + 1 условный запрос");
    assert!(
        requests[1]
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("if-none-match") && v == "W/\"v1\""),
        "второй запрос обязан быть условным: {:?}",
        requests[1].headers
    );
    assert_eq!(first.manifest.build_key, "buildA");
}

#[tokio::test]
async fn network_down_with_cache_returns_cached_with_age() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/manifest",
        200,
        vec![],
        vec![manifest_json(true)],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let clock = Arc::new(ManualClock::new(1_000));
    let online = fetcher(fake.clone(), fs.clone(), clock.clone(), Some("tok"), false, ManifestApiMode::New);
    let _ = online.fetch(&key(), "stable").await.unwrap();

    clock.advance_ms(120_000);
    let offline = fetcher(fake, fs, clock, None, true, ManifestApiMode::New);
    let info = offline.fetch(&key(), "stable").await.unwrap();
    assert_eq!(info.source, ManifestSource::Cached);
    assert_eq!(info.cache_age_ms, 120_000);
}

#[tokio::test]
async fn network_down_without_cache_is_network_transient() {
    let fake = FakeHttpClient::new();
    let fs = Arc::new(FakeFileSystem::new());
    let fetcher = fetcher(
        fake,
        fs,
        Arc::new(ManualClock::new(0)),
        None,
        true,
        ManifestApiMode::New,
    );
    let err = fetcher.fetch(&key(), "stable").await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::NetworkTransient);
}

#[tokio::test]
async fn cache_of_other_instance_key_is_not_mixed() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/manifest",
        200,
        vec![],
        vec![manifest_json(true)],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let clock = Arc::new(ManualClock::new(1_000));
    let online = fetcher(fake.clone(), fs.clone(), clock.clone(), Some("tok"), false, ManifestApiMode::New);
    let _ = online.fetch(&key(), "stable").await.unwrap();

    let other = InstanceKey {
        server_id: "srv2".to_string(),
        build_key: "buildA".to_string(),
        loader: "fabric".to_string(),
    };
    assert!(online.state(&other).await.unwrap().is_none());
    let offline = fetcher(fake, fs, clock, None, true, ManifestApiMode::New);
    let err = offline.fetch(&other, "stable").await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::NetworkTransient);
}

#[tokio::test]
async fn no_token_and_no_cache_is_unauthorized() {
    let fake = FakeHttpClient::new();
    let fetcher = fetcher(
        fake,
        Arc::new(FakeFileSystem::new()),
        Arc::new(ManualClock::new(0)),
        None,
        false,
        ManifestApiMode::New,
    );
    let err = fetcher.fetch(&key(), "stable").await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::Unauthorized);
}

#[tokio::test]
async fn legacy_manifest_maps_public_endpoint_without_token() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/manifest",
        200,
        vec![],
        vec![br#"{"buildId":42,"name":"Legacy Pack","version":"2026.1","loader":{"minecraft":"1.21.1","kind":"fabric","version":"0.16"},"files":[{"path":"mods/sodium.jar","url":"https://cdn.example/files/sodium.jar","sha1":"abc123","size":10,"side":"client","kind":"mod","overwrite":true,"optional":true,"enabledByDefault":false,"modId":"sodium","conflictsWith":[],"profiles":["perf"]}],"externalModPolicy":{"allowlist":[],"blockRules":[],"purgeExternal":false},"modProfiles":[{"key":"perf","name":"Performance"}]}"#.to_vec()],
    );
    let fetcher = fetcher(
        fake,
        Arc::new(FakeFileSystem::new()),
        Arc::new(ManualClock::new(0)),
        None,
        false,
        ManifestApiMode::Legacy,
    );
    let info = fetcher.fetch(&key(), "stable").await.unwrap();
    assert_eq!(info.manifest.loader, LoaderKindDomain::Fabric);
    assert_eq!(info.manifest.build_key, "42");
    assert_eq!(info.manifest.server_id, "srv1");
    assert_eq!(info.manifest.files[0].mod_id, "sodium");
    assert_eq!(info.manifest.files[0].sha1.as_deref(), Some("abc123"));
    assert!(!info.manifest.files[0].enabled_by_default);
    assert_eq!(info.manifest.files[0].profiles, vec!["perf".to_string()]);
    assert_eq!(info.manifest.profiles.len(), 1);
    // Loader version from the legacy manifest must survive into
    // jvm_policy (the launch installer reads it from there).
    assert_eq!(
        info.manifest
            .jvm_policy
            .as_ref()
            .and_then(|v| v.get("loader_version"))
            .and_then(|v| v.as_str()),
        Some("0.16")
    );
}
