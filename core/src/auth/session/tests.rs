use std::path::PathBuf;

use super::*;
use crate::auth::api::AuthApi;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::logs::LogFilter;
use crate::operations::OperationSnapshotDomain;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{
    FakeDnsResolver, FakeFileSystem, FakeHttpClient, InMemoryLocalStore, InMemorySecretStore,
};
use crate::ports::idgen::DeterministicIdGen;
use crate::ports::secret::SecretStore as _;

pub(super) fn hdr() -> Vec<(String, String)> {
    vec![("content-type".to_string(), "application/json".to_string())]
}

pub(super) fn tokens_body(access: &str, refresh: &str, expires_ms: i64, banned: bool) -> Vec<u8> {
    format!(
        r#"{{"access":{{"launcher":"{access}","admin":"{access}","ygg":"{access}"}},"refresh_token":"{refresh}","access_expires_at_ms":{{"launcher":{expires_ms},"admin":{expires_ms},"ygg":{expires_ms}}},"profile":{{"profile_id":"u1","username":"Steve","banned":{banned}}}}}"#
    )
    .into_bytes()
}

pub(super) fn challenge_body(
    challenge_id: &str,
    status: &str,
    purpose: &str,
    tokens: Option<Vec<u8>>,
    expires_ms: i64,
) -> Vec<u8> {
    let tokens_json = match tokens {
        Some(body) => String::from_utf8(body).unwrap(),
        None => "null".to_string(),
    };
    format!(
        r#"{{"challenge_id":"{challenge_id}","purpose":"{purpose}","status":"{status}","expires_at_ms":{expires_ms},"tokens":{tokens_json}}}"#
    )
    .into_bytes()
}

pub(super) struct Harness {
    pub(super) actor: SessionActor,
    pub(super) registry: Arc<OperationRegistry>,
    pub(super) secret: Arc<InMemorySecretStore>,
    pub(super) fs: Arc<FakeFileSystem>,
    pub(super) paths: DataPaths,
    pub(super) clock: ManualClock,
    pub(super) hub: Arc<LogHub>,
    pub(super) fake: FakeHttpClient,
}

pub(super) fn harness_with_api(fake: FakeHttpClient, api: AuthApi) -> Harness {
    let secret = Arc::new(InMemorySecretStore::default());
    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let clock = ManualClock::new(1_000);
    let hub = Arc::new(LogHub::new(
        Arc::new(ManualClock::new(1_000)),
        fs.clone(),
        PathBuf::from("logs/core.log"),
    ));
    let registry = Arc::new(OperationRegistry::new(Arc::new(DeterministicIdGen::new(3))));
    let actor = SessionActor::spawn_with_store(
        secret.clone(),
        api,
        fs.clone(),
        paths.clone(),
        Arc::new(clock.clone()),
        registry.clone(),
        Arc::new(InMemoryLocalStore::new()),
        Arc::new(DeterministicIdGen::new(11)),
        Some(hub.clone()),
    );
    Harness {
        actor,
        registry,
        secret,
        fs,
        paths,
        clock,
        hub,
        fake,
    }
}

pub(super) fn harness(fake: FakeHttpClient) -> Harness {
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ));
    harness_with_api(fake, AuthApi::new(backend))
}

pub(super) fn legacy_harness(fake: FakeHttpClient) -> Harness {
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ));
    harness_with_api(fake, AuthApi::legacy(backend))
}

pub(super) async fn wait_finished(
    registry: &OperationRegistry,
    op: &str,
) -> OperationSnapshotDomain {
    for _ in 0..400 {
        if let Some(snap) = registry.snapshot(op) {
            if snap.state != "running" {
                return snap;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("операция {op} не завершилась");
}

pub(super) async fn logged_in_harness() -> Harness {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body(
            "",
            "authenticated",
            "login",
            Some(tokens_body("ACCESS-1", "REFRESH-1", 10_000_000, false)),
            0,
        )],
    );
    let h = harness(fake);
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let _ = wait_finished(&h.registry, &op).await;
    h
}

#[tokio::test]
async fn validation_boundaries() {
    let fake = FakeHttpClient::new();
    let h = harness(fake.clone());
    for (username, password) in [
        ("ab", "password123"),
        ("abcdefghijklmnopqrstu", "password123"),
        ("bad name", "password123"),
        ("Steve_1", "short"),
    ] {
        assert!(h.actor.login(username.to_string(), password.to_string()).await.is_err());
    }
    let err = h
        .actor
        .login("Steve_1".to_string(), "a".repeat(513))
        .await
        .unwrap_err();
    assert_eq!(err.code, "auth.invalid_password");
    assert!(fake.requests().is_empty());

    // Границы валидны: ник 3 и 16 символов, пароль 6 и 512 байт (в т.ч. UTF-8).
    for (username, password) in [
        ("ab3", "123456"),
        ("abcdefghijklmnop", &"a".repeat(512)),
        ("Steve_1", &"é".repeat(256)),
    ] {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/login",
            200,
            hdr(),
            vec![challenge_body(
                "",
                "authenticated",
                "login",
                Some(tokens_body("ACCESS-1", "REFRESH-1", 10_000_000, false)),
                0,
            )],
        );
        let h = harness(fake);
        let op = h
            .actor
            .login(username.to_string(), password.to_string())
            .await
            .unwrap();
        let snap = wait_finished(&h.registry, &op).await;
        assert_eq!(snap.state, "succeeded", "user={username} pwlen={}", password.len());
    }
}

#[tokio::test]
async fn login_stores_scoped_keys_and_profile_cache() {
    let h = logged_in_harness().await;
    let current = h.secret.get("session:current").await.unwrap().unwrap();
    assert!(current.contains("\"profile_id\":\"u1\""));
    assert!(current.contains("\"generation\":1"));
    assert_eq!(
        h.secret.get("session:u1:refresh:device").await.unwrap(),
        Some("REFRESH-1".to_string())
    );
    for scope in ["launcher", "admin", "ygg"] {
        assert_eq!(
            h.secret
                .get(&format!("session:u1:access:{scope}"))
                .await
                .unwrap(),
            Some("ACCESS-1".to_string())
        );
    }
    let cache = h.fs.file_bytes(&h.paths.profile_cache()).unwrap();
    let cache_text = String::from_utf8(cache).unwrap();
    assert!(cache_text.contains("\"generation\":1"));
    assert!(!cache_text.contains("ACCESS-1"), "токен не должен лежать в profile-cache");
    let profile = h.actor.get_session().await.unwrap().unwrap();
    assert_eq!(profile.generation, 1);
}

#[tokio::test]
async fn banned_user_can_still_get_session() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body(
            "",
            "authenticated",
            "login",
            Some(tokens_body("ACCESS-1", "REFRESH-1", 10_000_000, true)),
            0,
        )],
    );
    let h = harness(fake);
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let _ = wait_finished(&h.registry, &op).await;
    let profile = h.actor.get_session().await.unwrap().expect("сессия есть");
    assert!(profile.banned, "бан в профиле виден, но не блокирует GetSession");
}

#[tokio::test]
async fn passwordless_awaiting_then_authenticated() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/passwordless",
        200,
        hdr(),
        vec![challenge_body("pw-1", "awaiting_telegram", "passwordless", None, 1_060_000)],
    );
    fake.add_route_sequence(
        "GET",
        "http://127.0.0.1:8080/auth/challenge/",
        vec![
            (200, hdr(), vec![challenge_body("pw-1", "pending", "passwordless", None, 1_060_000)]),
            (200, hdr(), vec![challenge_body("pw-1", "approved", "passwordless", Some(tokens_body("ACCESS-PW", "REFRESH-PW", 10_000_000, false)), 1_060_000)]),
        ],
    );
    let h = harness(fake);
    let op = h.actor.start_passwordless("Steve".to_string()).await.unwrap();
    let _ = wait_finished(&h.registry, &op).await;
    let mut rx = h.registry.subscribe(&op, 0).unwrap();
    let mut phases = Vec::new();
    while let Ok(snap) = rx.try_recv() {
        phases.push(snap.phase);
    }
    assert!(phases.iter().any(|p| p == "auth.awaiting_telegram"), "phases={phases:?}");
    assert_eq!(phases.last().map(|p| p.as_str()), Some("auth.authenticated"));
    assert!(h.actor.get_session().await.unwrap().is_some());
}
