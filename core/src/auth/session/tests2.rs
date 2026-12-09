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
use super::tests::*;

#[tokio::test]
async fn reset_confirm_purpose_mismatch_then_happy_path() {
    // Логин-challenge нельзя подтвердить как reset.
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body("chal-login", "awaiting_telegram", "login_2fa", None, 10_000_000_000)],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/auth/challenge/",
        200,
        hdr(),
        vec![challenge_body("chal-login", "pending", "login_2fa", None, 10_000_000_000)],
    );
    let h = harness(fake.clone());
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    for _ in 0..200 {
        if h.registry.snapshot(&op).map(|s| s.phase) == Some("auth.awaiting_telegram".to_string()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let err = h
        .actor
        .confirm_password_reset(
            "Steve".to_string(),
            "chal-login".to_string(),
            "123456".to_string(),
            "newpassword".to_string(),
        )
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Conflict);
    assert_eq!(err.code, "auth.purpose_mismatch");
    assert!(
        !fake.requests().iter().any(|r| r.url.contains("reset/confirm")),
        "confirm не должен уходить в сеть при чужом purpose"
    );
    h.actor.cancel_operation(&op).await.unwrap();
    let _ = wait_finished(&h.registry, &op).await;

    // Счастливый reset: approve кнопкой -> confirm с кодом.
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/reset/request",
        200,
        hdr(),
        vec![challenge_body("reset-1", "awaiting_telegram", "password_reset", None, 1_060_000)],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/auth/challenge/reset-1",
        200,
        hdr(),
        vec![challenge_body("reset-1", "approved", "password_reset", None, 1_060_000)],
    );
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/reset/confirm",
        204,
        vec![],
        vec![],
    );
    let h = harness(fake.clone());
    let op = h.actor.start_password_reset("Steve".to_string()).await.unwrap();
    let snap = wait_finished(&h.registry, &op).await;
    assert_eq!(snap.state, "succeeded");
    h.actor
        .confirm_password_reset(
            "Steve".to_string(),
            "reset-1".to_string(),
            "123456".to_string(),
            "newpassword".to_string(),
        )
        .await
        .unwrap();
    assert!(fake.requests().iter().any(|r| r.url.contains("reset/confirm")));
}

#[tokio::test]
async fn token_absent_from_all_responses_and_logs() {
    let h = logged_in_harness().await;
    let profile = h.actor.get_session().await.unwrap().unwrap();
    let mut corpus = format!("{profile:?}\n");
    let filter = LogFilter::default().compile().unwrap();
    for record in h.hub.snapshot(&filter, 0) {
        corpus.push_str(&record.message);
        corpus.push('\n');
    }
    let cache = h.fs.file_bytes(&h.paths.profile_cache()).unwrap();
    corpus.push_str(&String::from_utf8_lossy(&cache));
    for secret in ["ACCESS-1", "REFRESH-1"] {
        assert!(!corpus.contains(secret), "секрет {secret} утёк в выходы: {corpus:?}");
    }
}

#[tokio::test]
async fn token_profile_generation_mismatch_is_corrupt_state() {
    let h = logged_in_harness().await;
    let cache_path = h.paths.profile_cache();
    let mut value: serde_json::Value =
        serde_json::from_slice(&h.fs.file_bytes(&cache_path).unwrap()).unwrap();
    value["generation"] = serde_json::json!(999);
    h.fs.seed_file(&cache_path, serde_json::to_vec(&value).unwrap());

    let err = h.actor.get_session().await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::CorruptState);
    assert_eq!(err.code, "auth.session_desync");
    let filter = LogFilter::default().compile().unwrap();
    assert!(
        h.hub
            .snapshot(&filter, 0)
            .iter()
            .any(|r| r.message.contains("session_desync")),
        "desync обязан логироваться"
    );
}

#[tokio::test]
async fn refresh_rotation_then_rejected_old_refresh_clears_session() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body("", "authenticated", "login", Some(tokens_body("ACCESS-OLD", "REFRESH-OLD", 2_000, false)), 0)],
    );
    fake.add_route_sequence(
        "POST",
        "http://127.0.0.1:8080/auth/refresh",
        vec![
            (200, hdr(), vec![tokens_body("ACCESS-NEW", "REFRESH-NEW", 3_000, false)]),
            (401, hdr(), vec![b"unauthorized".to_vec()]),
        ],
    );
    let h = harness(fake.clone());
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let _ = wait_finished(&h.registry, &op).await;

    h.clock.advance_ms(5_000); // 6000 > 2000: access истёк
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("ACCESS-NEW".to_string())
    );
    let all_requests = fake.requests();
    let refresh_reqs: Vec<_> = all_requests
        .iter()
        .filter(|r| r.url.ends_with("/auth/refresh"))
        .collect();
    assert_eq!(refresh_reqs.len(), 1);
    assert!(
        String::from_utf8_lossy(&refresh_reqs[0].body).contains("REFRESH-OLD"),
        "refresh обязан предъявить старый refresh"
    );
    assert_eq!(
        h.secret.get("session:u1:refresh:device").await.unwrap(),
        Some("REFRESH-NEW".to_string())
    );

    h.clock.advance_ms(5_000); // 11000 > 3000: второй refresh отклонён (401)
    assert_eq!(h.actor.access_token("launcher").await.unwrap(), None);
    assert!(h.actor.get_session().await.unwrap().is_none());
    assert_eq!(h.secret.get("session:current").await.unwrap(), None);
    assert!(!h.fs.exists(&h.paths.profile_cache()).await);
}

#[tokio::test]
async fn logout_clears_locally_even_when_server_revoke_fails() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body("", "authenticated", "login", Some(tokens_body("ACCESS-1", "REFRESH-1", 10_000_000, false)), 0)],
    );
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/logout",
        500,
        hdr(),
        vec![b"boom".to_vec()],
    );
    let h = harness(fake.clone());
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let _ = wait_finished(&h.registry, &op).await;
    assert!(h.actor.get_session().await.unwrap().is_some());

    h.actor.logout().await.unwrap();
    assert!(fake.requests().iter().any(|r| r.url.contains("/auth/logout")));
    assert!(h.actor.get_session().await.unwrap().is_none());
    assert_eq!(h.secret.get("session:u1:refresh:device").await.unwrap(), None);
    assert_eq!(h.secret.get("session:current").await.unwrap(), None);
}

#[tokio::test]
async fn legacy_login_passwordless_and_refresh_revalidate() {
    // Legacy login: один токен во все scopes, refresh — перевалидация.
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/api/login",
        200,
        hdr(),
        vec![br#"{"status":"ok","profile":{"id":"u9","name":"LegacySteve","ban":null},"token":"LEGACY-TOK"}"#.to_vec()],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/api/session",
        200,
        hdr(),
        vec![br#"{"profile":{"id":"u9","name":"LegacySteve","ban":null}}"#.to_vec()],
    );
    let h = legacy_harness(fake);
    let op = h
        .actor
        .login("LegacySteve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let snap = wait_finished(&h.registry, &op).await;
    assert_eq!(snap.state, "succeeded");
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("LEGACY-TOK".to_string())
    );
    assert_eq!(
        h.actor.access_token("ygg").await.unwrap(),
        Some("LEGACY-TOK".to_string()),
        "legacy-токен кладётся во все scopes совместимости"
    );
    let profile = h.actor.get_session().await.unwrap().unwrap();
    assert_eq!(profile.username, "LegacySteve");

    // Legacy passwordless: маршрут опроса выбирается по purpose.
    // Status-маршрут регистрируем первым: FakeHttpClient матчит по префиксу.
    let fake = FakeHttpClient::new();
    fake.add_route_sequence(
        "POST",
        "http://127.0.0.1:8080/api/login/passwordless/status",
        vec![
            (200, hdr(), vec![br#"{"status":"pending"}"#.to_vec()]),
            (200, hdr(), vec![br#"{"status":"approved","auth":{"profile":{"id":"u9","name":"LegacySteve","ban":null},"token":"LEGACY-TOK"}}"#.to_vec()]),
        ],
    );
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/api/login/passwordless",
        200,
        hdr(),
        vec![br#"{"status":"two_factor_required","challenge":"leg-1","buttonApproval":true}"#.to_vec()],
    );
    let h = legacy_harness(fake);
    let op = h.actor.start_passwordless("LegacySteve".to_string()).await.unwrap();
    let snap = wait_finished(&h.registry, &op).await;
    assert_eq!(snap.state, "succeeded");
    assert!(h.actor.get_session().await.unwrap().is_some());
}
