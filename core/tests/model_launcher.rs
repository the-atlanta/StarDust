//! Model-based тест настроек (TESTING §2, слайс 0): случайные
//! последовательности патчей гоняются против настоящей реализации
//! `SettingsActor` на `FakeFileSystem`; модель — `Option<Settings>`,
//! отсутствующие поля никогда не меняются.

use std::path::PathBuf;
use std::sync::Arc;

use proptest::prelude::*;
use stardust_core::logs::{
    LogFilter, LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain,
};
use stardust_core::ports::clock::ManualClock;
use stardust_core::ports::fake::FakeFileSystem;
use stardust_core::settings::{Settings, SettingsActor, SettingsPatchDomain};

fn settings_path() -> PathBuf {
    PathBuf::from("settings.json")
}

fn apply_model(current: Settings, patch: &SettingsPatchDomain) -> Settings {
    Settings {
        dynamic_color: patch.dynamic_color.unwrap_or(current.dynamic_color),
        legacy_design: patch.legacy_design.unwrap_or(current.legacy_design),
        animations: patch.animations.unwrap_or(current.animations),
        download_concurrency: patch
            .download_concurrency
            .unwrap_or(current.download_concurrency),
        preload_disabled_mods: patch
            .preload_disabled_mods
            .unwrap_or(current.preload_disabled_mods),
        jvm_collector: patch.jvm_collector.clone().unwrap_or(current.jvm_collector),
        jvm_preset: patch.jvm_preset.clone().unwrap_or(current.jvm_preset),
        jvm_custom_args: patch.jvm_custom_args.clone().unwrap_or(current.jvm_custom_args),
        update_channel: patch.update_channel.clone().unwrap_or(current.update_channel),
        map_url: patch.map_url.clone().or(current.map_url.clone()),
        memory_mb: patch.memory_mb.unwrap_or(current.memory_mb),
        java_provider: patch.java_provider.clone().unwrap_or(current.java_provider),
        java_custom_path: match &patch.java_custom_path {
            Some(value) => value.clone(),
            None => current.java_custom_path,
        },
        proxy_type: patch.proxy_type.clone().unwrap_or(current.proxy_type),
    }
}

#[tokio::test]
async fn parallel_patches_to_different_fields_both_apply() {
    let fs = Arc::new(FakeFileSystem::new());
    let actor = SettingsActor::spawn(fs, settings_path());

    let a = actor.clone();
    let b = actor.clone();
    let (first, second) = tokio::join!(
        a.patch(SettingsPatchDomain {
            legacy_design: Some(true),
            ..Default::default()
        }),
        b.patch(SettingsPatchDomain {
            dynamic_color: Some(false),
            ..Default::default()
        }),
    );
    first.unwrap();
    second.unwrap();

    let got = actor.get().await.unwrap();
    assert!(got.legacy_design, "первый параллельный патч потерян");
    assert!(!got.dynamic_color, "второй параллельный патч потерян");
    assert!(got.animations);
}

fn patch_strategy() -> impl Strategy<Value = SettingsPatchDomain> {
    (
        prop::option::of(any::<bool>()),
        prop::option::of(any::<bool>()),
        prop::option::of(any::<bool>()),
    )
        .prop_map(|(dynamic_color, legacy_design, animations)| SettingsPatchDomain {
            dynamic_color,
            legacy_design,
            animations,
            download_concurrency: None,
            preload_disabled_mods: None,
            jvm_collector: None,
            jvm_preset: None,
            jvm_custom_args: None,
            update_channel: None,
            map_url: None,
            memory_mb: None,
            java_provider: None,
            java_custom_path: None,
            proxy_type: None,
        })
}

// ---------- Логи (Task 1, Step 1): фильтр не теряет/не дублирует ----------

fn log_input_strategy() -> impl Strategy<Value = LogRecordInput> {
    (
        prop_oneof![
            Just(LogLevelDomain::Debug),
            Just(LogLevelDomain::Info),
            Just(LogLevelDomain::Warn),
            Just(LogLevelDomain::Error)
        ],
        prop_oneof![
            Just(LogSourceDomain::Core),
            Just(LogSourceDomain::Game),
            Just(LogSourceDomain::Installer)
        ],
        prop_oneof![
            Just("core::auth".to_string()),
            Just("game::render".to_string()),
            Just("installer::fabric".to_string()),
            Just("stderr".to_string())
        ],
        prop_oneof![
            Just("hello world".to_string()),
            Just("crash detected".to_string()),
            Just("sync done ok".to_string()),
            Just("loading chunk 42".to_string()),
            Just("ERROR happened".to_string())
        ],
    )
        .prop_map(|(level, source, target, message)| LogRecordInput {
            level,
            source,
            target,
            message,
            operation_id: None,
            instance_key: None,
            session_id: None,
        })
}

fn log_filter_strategy() -> impl Strategy<Value = LogFilter> {
    (
        prop::option::of(prop_oneof![
            Just(LogLevelDomain::Debug),
            Just(LogLevelDomain::Info),
            Just(LogLevelDomain::Warn),
            Just(LogLevelDomain::Error)
        ]),
        prop::option::of(prop_oneof![
            Just(LogSourceDomain::Core),
            Just(LogSourceDomain::Game),
            Just(LogSourceDomain::Installer)
        ]),
        prop::option::of(prop_oneof![
            Just("hello".to_string()),
            Just("crash".to_string()),
            Just("sync".to_string()),
            Just("zzz-no-match".to_string()),
            Just("core::".to_string())
        ]),
    )
        .prop_map(|(min_level, source, query)| LogFilter {
            min_level,
            source,
            query,
            regex: false,
        })
}

fn model_matches(input: &LogRecordInput, filter: &LogFilter) -> bool {
    if let Some(min) = filter.min_level {
        if input.level < min {
            return false;
        }
    }
    if let Some(source) = filter.source {
        if input.source != source {
            return false;
        }
    }
    if let Some(query) = &filter.query {
        let haystack = format!("{}: {}", input.target, input.message).to_lowercase();
        if !haystack.contains(&query.to_lowercase()) {
            return false;
        }
    }
    true
}

#[tokio::test]
async fn logs_equal_timestamp_and_level_keep_insertion_order() {
    let fs = Arc::new(FakeFileSystem::new());
    let clock = Arc::new(ManualClock::new(5_000));
    let hub = LogHub::new(
        clock,
        fs,
        PathBuf::from("logs/core.log"),
    );
    for message in ["first", "second", "third"] {
        hub.record(LogRecordInput {
            level: LogLevelDomain::Info,
            source: LogSourceDomain::Core,
            target: "test".to_string(),
            message: message.to_string(),
            operation_id: None,
            instance_key: None,
            session_id: None,
        });
    }
    let filter = LogFilter::default().compile().unwrap();
    let snapshot = hub.snapshot(&filter, 0);
    let messages: Vec<&str> = snapshot.iter().map(|r| r.message.as_str()).collect();
    assert_eq!(messages, vec!["first", "second", "third"]);
    assert!(snapshot.iter().all(|r| r.timestamp_ms == 5_000));
}

#[test]
fn logs_invalid_regex_is_error_not_empty_result() {
    let filter = LogFilter {
        min_level: None,
        source: None,
        query: Some("[".to_string()),
        regex: true,
    };
    let err = filter.compile().unwrap_err();
    assert_eq!(err.kind, stardust_core::error::ErrorKind::InvalidInput);
    assert_eq!(err.code, "logs.invalid_filter");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn logs_filter_snapshot_never_loses_or_duplicates(
        inputs in prop::collection::vec(log_input_strategy(), 0..=120usize),
        filter in log_filter_strategy(),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime для model-теста логов");
        runtime.block_on(async {
            let fs = Arc::new(FakeFileSystem::new());
            let hub = LogHub::new(
                Arc::new(ManualClock::new(1_000)),
                fs,
                PathBuf::from("logs/core.log"),
            );
            for input in &inputs {
                hub.record(input.clone());
            }
            let compiled = filter.compile().unwrap();
            let snapshot = hub.snapshot(&compiled, 0);

            // Порядок по seq строго возрастает, дублей нет.
            for pair in snapshot.windows(2) {
                assert!(pair[0].seq < pair[1].seq, "seq не возрастает строго");
            }
            // seq — ровно порядковые номера совпавших по модели записей.
            let expected_seqs: Vec<u64> = inputs
                .iter()
                .enumerate()
                .filter(|(_, input)| model_matches(input, &filter))
                .map(|(index, _)| index as u64 + 1)
                .collect();
            let actual_seqs: Vec<u64> = snapshot.iter().map(|r| r.seq).collect();
            assert_eq!(actual_seqs, expected_seqs);
        });
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn patch_sequences_match_model(
        patches in prop::collection::vec(patch_strategy(), 1..=200usize),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime для model-теста");
        runtime.block_on(async {
            let fs = Arc::new(FakeFileSystem::new());
            let actor = SettingsActor::spawn(fs, settings_path());
            let mut model: Option<Settings> = None;
            for patch in &patches {
                actor.patch(patch.clone()).await.expect("patch применяется");
                model = Some(apply_model(
                    model.unwrap_or_default(),
                    patch,
                ));
                let got = actor.get().await.expect("get после patch");
                assert_eq!(Some(got), model, "состояние разошлось с моделью");
            }
        });
    }
}

// ---------- Auth-автомат (Task 2, Step 3): события TESTING §2 ----------

use stardust_core::auth::api::AuthApi;
use stardust_core::auth::session::SessionActor;
use stardust_core::backend::{AllowlistPolicy, BackendClient};
use stardust_core::error::ErrorKind;
use stardust_core::logs::{LogFilter as LogDomainFilter, LogHub as AuthLogHub};
use stardust_core::operations::{OperationRegistry, OperationSnapshotDomain};
use stardust_core::paths::DataPaths;
use stardust_core::ports::fake::{
    FakeDnsResolver, FakeHttpClient, InMemoryLocalStore, InMemorySecretStore,
};
use stardust_core::ports::secret::SecretStore as _;
use stardust_core::ports::{DeterministicIdGen, LocalStore as _};

const JSON_HDR: [(&str, &str); 1] = [("content-type", "application/json")];

fn hdr() -> Vec<(String, String)> {
    JSON_HDR.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn tokens_body(access: &str, refresh: &str, expires_ms: i64) -> Vec<u8> {
    format!(
        r#"{{"access":{{"launcher":"{access}","admin":"{access}","ygg":"{access}"}},"refresh_token":"{refresh}","access_expires_at_ms":{{"launcher":{expires_ms},"admin":{expires_ms},"ygg":{expires_ms}}},"profile":{{"profile_id":"u1","username":"Steve","banned":false}}}}"#
    )
    .into_bytes()
}

fn challenge_body(status: &str, purpose: &str, tokens: Option<Vec<u8>>, expires_ms: i64) -> Vec<u8> {
    let tokens_json = match tokens {
        Some(body) => String::from_utf8(body).unwrap(),
        None => "null".to_string(),
    };
    format!(
        r#"{{"challenge_id":"chal-1","purpose":"{purpose}","status":"{status}","expires_at_ms":{expires_ms},"tokens":{tokens_json}}}"#
    )
    .into_bytes()
}

struct AuthHarness {
    actor: SessionActor,
    registry: Arc<OperationRegistry>,
    secret: Arc<InMemorySecretStore>,
    store: Arc<InMemoryLocalStore>,
    clock: ManualClock,
    hub: Arc<AuthLogHub>,
    fake: FakeHttpClient,
}

fn auth_harness(fake: FakeHttpClient) -> AuthHarness {
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ));
    let api = AuthApi::new(backend);
    let secret = Arc::new(InMemorySecretStore::default());
    let store = Arc::new(InMemoryLocalStore::new());
    let clock = ManualClock::new(1_000);
    let fs = Arc::new(FakeFileSystem::new());
    let hub = Arc::new(AuthLogHub::new(
        Arc::new(ManualClock::new(1_000)),
        fs.clone(),
        PathBuf::from("logs/core.log"),
    ));
    let registry = Arc::new(OperationRegistry::new(Arc::new(DeterministicIdGen::new(42))));
    let actor = SessionActor::spawn_with_store(
        secret.clone(),
        api,
        fs,
        DataPaths::new(PathBuf::from("data")),
        Arc::new(clock.clone()),
        registry.clone(),
        store.clone(),
        Arc::new(DeterministicIdGen::new(7)),
        Some(hub.clone()),
    );
    AuthHarness {
        actor,
        registry,
        secret,
        store,
        clock,
        hub,
        fake,
    }
}

async fn wait_op_finished(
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
    panic!("операция {op} не завершилась вовремя");
}

#[tokio::test]
async fn auth_login_ok_terminal_and_tokens_absent() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body(
            "authenticated",
            "login",
            Some(tokens_body("ACCESS-SECRET-1", "REFRESH-SECRET-1", 10_000_000)),
            0,
        )],
    );
    let h = auth_harness(fake);
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let snap = wait_op_finished(&h.registry, &op).await;
    assert_eq!(snap.state, "succeeded");
    assert_eq!(snap.phase, "auth.authenticated");

    let profile = h.actor.get_session().await.unwrap().expect("сессия есть");
    assert_eq!(profile.username, "Steve");
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("ACCESS-SECRET-1".to_string())
    );

    let snap_debug = format!("{:?}", snap);
    assert!(!snap_debug.contains("ACCESS-SECRET-1"));
    assert!(!snap_debug.contains("REFRESH-SECRET-1"));
    let filter = LogDomainFilter::default().compile().unwrap();
    let logs_text: String = h
        .hub
        .snapshot(&filter, 0)
        .iter()
        .map(|r| r.message.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!logs_text.contains("ACCESS-SECRET-1"), "токен в логах: {logs_text}");
    assert!(!logs_text.contains("REFRESH-SECRET-1"));
}

#[tokio::test]
async fn auth_login_needs_telegram_then_approved() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body("awaiting_telegram", "login_2fa", None, 1_060_000)],
    );
    fake.add_route_sequence(
        "GET",
        "http://127.0.0.1:8080/auth/challenge/",
        vec![
            (200, hdr(), vec![challenge_body("pending", "login_2fa", None, 1_060_000)]),
            (200, hdr(), vec![challenge_body("pending", "login_2fa", None, 1_060_000)]),
            (
                200,
                hdr(),
                vec![challenge_body(
                    "approved",
                    "login_2fa",
                    Some(tokens_body("ACCESS-TG", "REFRESH-TG", 10_000_000)),
                    1_060_000,
                )],
            ),
        ],
    );
    let h = auth_harness(fake);
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let snap = wait_op_finished(&h.registry, &op).await;
    assert_eq!(snap.state, "succeeded");
    assert_eq!(snap.phase, "auth.authenticated");
    assert!(h.actor.get_session().await.unwrap().is_some());
}

#[tokio::test]
async fn auth_login_telegram_denied_and_expired_are_terminal_failures() {
    for (status, expected_phase) in [("denied", "auth.denied"), ("expired", "auth.expired")] {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/login",
            200,
            hdr(),
            vec![challenge_body("awaiting_telegram", "login_2fa", None, 1_060_000)],
        );
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/auth/challenge/",
            200,
            hdr(),
            vec![challenge_body(status, "login_2fa", None, 1_060_000)],
        );
        let h = auth_harness(fake);
        let op = h
            .actor
            .login("Steve".to_string(), "password123".to_string())
            .await
            .unwrap();
        let snap = wait_op_finished(&h.registry, &op).await;
        assert_eq!(snap.state, "failed", "status={status}");
        assert_eq!(snap.phase, expected_phase, "status={status}");
        assert!(h.actor.get_session().await.unwrap().is_none());
    }
}

#[tokio::test]
async fn auth_cancel_stops_polling() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body("awaiting_telegram", "login_2fa", None, 10_000_000_000)],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/auth/challenge/",
        200,
        hdr(),
        vec![challenge_body("pending", "login_2fa", None, 10_000_000_000)],
    );
    let h = auth_harness(fake.clone());
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    // Дождаться первой фазы ожидания.
    for _ in 0..200 {
        if let Some(snap) = h.registry.snapshot(&op) {
            if snap.phase == "auth.awaiting_telegram" || snap.phase == "auth.polling" {
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    h.actor.cancel_operation(&op).await.unwrap();
    let snap = wait_op_finished(&h.registry, &op).await;
    assert_eq!(snap.state, "cancelled");
    assert_eq!(snap.phase, "auth.cancelled");
    let count_after_finish = h
        .fake
        .requests()
        .iter()
        .filter(|r| r.url.contains("/auth/challenge/"))
        .count();
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let count_later = h
        .fake
        .requests()
        .iter()
        .filter(|r| r.url.contains("/auth/challenge/"))
        .count();
    assert_eq!(count_after_finish, count_later, "после Cancel поллинг не остановился");
}

#[tokio::test]
async fn auth_network500_and_ratelimit_fail_without_session() {
    // 500 -> NetworkTransient
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        500,
        hdr(),
        vec![b"oops".to_vec()],
    );
    let h = auth_harness(fake);
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let snap = wait_op_finished(&h.registry, &op).await;
    assert_eq!(snap.state, "failed");
    let err = snap.error.expect("ошибка операции");
    assert_eq!(err.kind, ErrorKind::NetworkTransient);
    assert!(h.actor.get_session().await.unwrap().is_none());

    // 429 + Retry-After -> RateLimited с debug_ref
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        429,
        vec![
            ("retry-after".to_string(), "7".to_string()),
            ("content-type".to_string(), "application/json".to_string()),
        ],
        vec![b"slow down".to_vec()],
    );
    let h = auth_harness(fake);
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let snap = wait_op_finished(&h.registry, &op).await;
    let err = snap.error.expect("ошибка операции");
    assert_eq!(err.kind, ErrorKind::RateLimited);
    assert_eq!(err.debug_ref.as_deref(), Some("7"));
}

#[tokio::test]
async fn auth_reset_purpose_cannot_complete_login() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body("awaiting_telegram", "password_reset", None, 1_060_000)],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/auth/challenge/",
        200,
        hdr(),
        vec![challenge_body(
            "approved",
            "password_reset",
            Some(tokens_body("ACCESS-RESET", "REFRESH-RESET", 10_000_000)),
            1_060_000,
        )],
    );
    let h = auth_harness(fake);
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let snap = wait_op_finished(&h.registry, &op).await;
    assert_eq!(snap.state, "failed");
    let err = snap.error.expect("ошибка операции");
    assert_eq!(err.kind, ErrorKind::Conflict);
    assert_eq!(err.code, "auth.purpose_mismatch");
    assert!(h.actor.get_session().await.unwrap().is_none());
}

#[tokio::test]
async fn auth_clock_advance_past_ttl_refreshes_once_and_rotates() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr(),
        vec![challenge_body(
            "authenticated",
            "login",
            Some(tokens_body("ACCESS-OLD", "REFRESH-OLD", 2_000)),
            0,
        )],
    );
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/refresh",
        200,
        hdr(),
        vec![tokens_body("ACCESS-NEW", "REFRESH-NEW", 10_000_000)],
    );
    let h = auth_harness(fake.clone());
    let op = h
        .actor
        .login("Steve".to_string(), "password123".to_string())
        .await
        .unwrap();
    let _ = wait_op_finished(&h.registry, &op).await;
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("ACCESS-OLD".to_string())
    );
    h.clock.advance_ms(5_000); // теперь 6000 > expires 2000
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("ACCESS-NEW".to_string())
    );
    let refresh_count = fake
        .requests()
        .iter()
        .filter(|r| r.url.ends_with("/auth/refresh"))
        .count();
    assert_eq!(refresh_count, 1, "автоматический refresh ровно один");
    // Ротированный refresh перезаписан, device_id стабилен между вызовами.
    assert_eq!(
        h.secret
            .get("session:u1:refresh:device")
            .await
            .unwrap(),
        Some("REFRESH-NEW".to_string())
    );
    let device_id = h.store.get("auth", "device_id").await.unwrap().expect("device_id");
    assert!(!device_id.is_empty());
    // Повторный вызов в пределах нового TTL refresh не дёргает.
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("ACCESS-NEW".to_string())
    );
    assert_eq!(
        fake.requests()
            .iter()
            .filter(|r| r.url.ends_with("/auth/refresh"))
            .count(),
        1
    );
}

// ---------- Modpack-модель (Task 3a, Step 6): офлайн-тогглы ----------

#[derive(Debug, Clone)]
enum ModEvent {
    Toggle(usize, bool),
    Select(Option<usize>),
    NetworkLost,
    NetworkBack,
}

fn mod_event_strategy() -> impl Strategy<Value = ModEvent> {
    prop_oneof![
        (0..3usize, any::<bool>()).prop_map(|(i, enabled)| ModEvent::Toggle(i, enabled)),
        prop::option::of(0..2usize).prop_map(ModEvent::Select),
        Just(ModEvent::NetworkLost),
        Just(ModEvent::NetworkBack),
    ]
}

struct ToggleTokenSource(std::sync::Arc<std::sync::atomic::AtomicBool>);

#[async_trait::async_trait]
impl stardust_core::modpack::manifest::ManifestTokenSource for ToggleTokenSource {
    async fn launcher_token(
        &self,
    ) -> stardust_core::error::Result<Option<String>> {
        if self.0.load(std::sync::atomic::Ordering::SeqCst) {
            Ok(Some("tok".to_string()))
        } else {
            Err(stardust_core::error::DomainError::new(
                stardust_core::error::ErrorKind::NetworkTransient,
                "net.down",
                true,
            ))
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn modpack_toggle_select_offline_model(events in prop::collection::vec(mod_event_strategy(), 1..=30usize)) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime для modpack-модели");
        runtime.block_on(async {
            use stardust_core::modpack::actor::{filter_manifest_for_profile, GameDirActor};
            use stardust_core::modpack::manifest::{
                ManifestApiMode, ManifestFetcher, ManifestSource as FetchSource,
            };
            use stardust_core::modpack::planner::{
                dis_path, is_enabled, plan, IndexFingerprint, IndexView, PlanAction,
            };
            use stardust_core::ports::FileSystem as _;

            let fs = Arc::new(FakeFileSystem::new());
            let paths = stardust_core::paths::DataPaths::new(PathBuf::from("data"));
            let key = stardust_core::paths::InstanceKey {
                server_id: "srv1".to_string(),
                build_key: "buildA".to_string(),
                loader: "fabric".to_string(),
            };
            let contents: Vec<(&str, &[u8])> = vec![
                ("mods/mod0.jar", b"content-zero"),
                ("mods/mod1.jar", b"content-one"),
                ("mods/mod2.jar", b"content-two"),
            ];
            let hash = |bytes: &[u8]| blake3::hash(bytes).to_hex().to_string();
            let manifest_json = serde_json::json!({
                "server_id": "srv1", "channel": "stable", "build_key": "buildA",
                "build_name": "Pack", "mc_version": "1.21.1", "loader": "fabric",
                "files": contents.iter().enumerate().map(|(i, (path, bytes))| {
                    let mut file = serde_json::json!({
                        "mod_id": format!("mod{i}"), "path": path, "size": bytes.len(),
                        "blake3": hash(bytes), "side": "both", "optional": true,
                        "enabled_by_default": true, "overwrite": true,
                    });
                    if i == 1 {
                        file["profiles"] = serde_json::json!(["perf"]);
                    }
                    file
                }).collect::<Vec<_>>(),
                "profiles": [
                    {"profile_id": "perf", "required_tags": []},
                    {"profile_id": "quality", "required_tags": []},
                ],
                "cdn_hosts": ["cdn.example"],
                "external_mod_policy": "audit_only",
            });
            let fake = FakeHttpClient::new();
            fake.add_route(
                "GET",
                "http://127.0.0.1:8080/manifest",
                200,
                vec![("content-type".to_string(), "application/json".to_string())],
                vec![serde_json::to_vec(&manifest_json).unwrap()],
            );
            let backend = Arc::new(BackendClient::new(
                Arc::new(fake),
                AllowlistPolicy {
                    allowed_hosts: vec!["127.0.0.1".to_string()],
                    allow_private_dev: true,
                },
                Arc::new(FakeDnsResolver::new()),
            ));
            let online = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let fs_dyn: Arc<dyn stardust_core::ports::FileSystem> = fs.clone();
            let fetcher = ManifestFetcher::new(
                backend,
                fs_dyn.clone(),
                paths.clone(),
                Arc::new(ManualClock::new(1_000)),
                "http://127.0.0.1:8080".to_string(),
                Arc::new(ToggleTokenSource(online.clone())),
                ManifestApiMode::New,
            );
            let actor = GameDirActor::spawn(fs_dyn.clone(), paths.clone());
            let info = fetcher.fetch(&key, "stable").await.expect("первый fetch");
            let manifest = info.manifest.clone();
            let _ = actor.get_choices(&key, &manifest).await.unwrap();

            // Сиed: mod0 включён, mod1 выключен (.dis), mod2 отсутствует.
            let instance_dir = paths.instance_dir(&key);
            fs.seed_file(instance_dir.join("mods/mod0.jar"), b"content-zero".to_vec());
            fs.seed_file(instance_dir.join("mods/mod1.jar.dis"), b"content-one".to_vec());

            let scan = |fs: &FakeFileSystem| {
                let mut index = IndexView::new();
                let mut present = std::collections::BTreeSet::new();
                for (path, _) in &contents {
                    for candidate in [path.to_string(), dis_path(path)] {
                        if let Some(bytes) = fs.file_bytes(&instance_dir.join(&candidate)) {
                            present.insert(candidate.clone());
                            index.insert(
                                candidate,
                                IndexFingerprint {
                                    size: bytes.len() as u64,
                                    mtime_ms: 0,
                                    blake3: Some(hash(&bytes)),
                                    sha1: None,
                                },
                            );
                        }
                    }
                }
                (index, present)
            };

            // Неизвестный профиль — ошибка без изменения состояния.
            assert!(actor.select_profile(&key, "ghost".to_string()).await.is_err());
            assert_eq!(actor.selected_profile(&key).await.unwrap(), None);

            for event in &events {
                match event {
                    ModEvent::Toggle(index, enabled) => {
                        let file = &manifest.files[index % manifest.files.len()];
                        actor
                            .set_enabled(&key, file.mod_id.clone(), *enabled)
                            .await
                            .expect("toggle по известному моду");
                    }
                    ModEvent::Select(None) => {}
                    ModEvent::Select(Some(index)) => {
                        let profile =
                            &manifest.profiles[index % manifest.profiles.len()];
                        actor
                            .select_profile(&key, profile.profile_id.clone())
                            .await
                            .expect("toggle по известному профилю");
                    }
                    ModEvent::NetworkLost => {
                        online.store(false, std::sync::atomic::Ordering::SeqCst);
                        let info = fetcher.fetch(&key, "stable").await.expect("кэш офлайн");
                        assert_eq!(info.source, FetchSource::Cached);
                    }
                    ModEvent::NetworkBack => {
                        online.store(true, std::sync::atomic::Ordering::SeqCst);
                        let _ = fetcher.fetch(&key, "stable").await.expect("fetch онлайн");
                    }
                }

                // После каждого шага: план применяется к fake-FS,
                // .dis-имя согласовано с choices.
                let choices = actor.get_choices(&key, &manifest).await.unwrap();
                let selected = actor.selected_profile(&key).await.unwrap();
                let filtered = filter_manifest_for_profile(&manifest, selected.as_deref());
                let (mut index, mut present) = scan(&fs);
                let actions = plan(&filtered, &choices, &index, &present, true).unwrap();
                for action in &actions {
                    match action {
                        PlanAction::Keep { .. } | PlanAction::SkipUserFile { .. }
                        | PlanAction::BlockConflict { .. } | PlanAction::AuditExternal { .. } => {}
                        PlanAction::Download { path, .. } => {
                            let bytes = contents
                                .iter()
                                .find(|(p, _)| p == path)
                                .map(|(_, b)| b.to_vec())
                                .expect("контент файла манифеста");
                            fs.write_atomic(&instance_dir.join(path), &bytes, 0o600)
                                .await
                                .unwrap();
                        }
                        PlanAction::RenameDis { from, to }
                        | PlanAction::RenameEnable { from, to } => {
                            fs.rename(&instance_dir.join(from), &instance_dir.join(to))
                                .await
                                .unwrap();
                        }
                        PlanAction::DeleteManaged { path, expect_blake3, expect_sha1 } => {
                            let matches = index.get(path).map(|fp| {
                                &fp.blake3 == expect_blake3 && &fp.sha1 == expect_sha1
                            }).unwrap_or(false);
                            if matches {
                                fs.remove(&instance_dir.join(path)).await.unwrap();
                            }
                        }
                    }
                }
                let (index2, present2) = scan(&fs);
                let _ = index2;
                present = present2;
                index = scan(&fs).0;
                let _ = (index, present.clone());
                for file in &filtered.files {
                    let enabled = is_enabled(file, &choices);
                    let present_enabled = present.contains(&file.path);
                    let present_dis = present.contains(&dis_path(&file.path));
                    if present_enabled || present_dis {
                        assert_eq!(
                            present_enabled, enabled,
                            "форма файла не согласована с выбором для {}",
                            file.mod_id
                        );
                        assert!(!(present_enabled && present_dis));
                    }
                }
            }
        });
    }
}

#[tokio::test]
async fn auth_validation_rejects_before_network() {
    let fake = FakeHttpClient::new();
    let h = auth_harness(fake.clone());
    for (username, password, code) in [
        ("ab", "password123", "auth.invalid_username"),
        ("abcdefghijklmnopqrstu", "password123", "auth.invalid_username"),
        ("bad name!", "password123", "auth.invalid_username"),
        ("Steve_1", "short", "auth.invalid_password"),
        ("Steve_1", &"é".repeat(300), "auth.invalid_password"),
    ] {
        let err = h
            .actor
            .login(username.to_string(), password.to_string())
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput, "user={username}");
        assert_eq!(err.code, code, "user={username}");
    }
    assert!(fake.requests().is_empty(), "валидация обязана быть до сети");
}

// ---------- Sync-модель (Task 3b, Step 6) ----------

#[derive(Debug, Clone)]
enum SyncEvent {
    Toggle(usize, bool),
    SyncNow,
    CancelSync,
    NetworkLost,
    NetworkBack,
    DiskFull(bool),
    CacheCorrupt,
}

fn sync_event_strategy() -> impl Strategy<Value = SyncEvent> {
    prop_oneof![
        (0..3usize, any::<bool>()).prop_map(|(i, enabled)| SyncEvent::Toggle(i, enabled)),
        Just(SyncEvent::SyncNow),
        Just(SyncEvent::CancelSync),
        Just(SyncEvent::NetworkLost),
        Just(SyncEvent::NetworkBack),
        any::<bool>().prop_map(SyncEvent::DiskFull),
        Just(SyncEvent::CacheCorrupt),
    ]
}

async fn wait_sync_finished(
    registry: &stardust_core::operations::OperationRegistry,
    op: &str,
) -> stardust_core::operations::OperationSnapshotDomain {
    for _ in 0..600 {
        if let Some(snap) = registry.snapshot(op) {
            if snap.state != "running" {
                return snap;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("sync-операция {op} не завершилась");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn sync_model_steps(events in prop::collection::vec(sync_event_strategy(), 1..=100usize)) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime для sync-модели");
        runtime.block_on(async {
            use stardust_core::downloader::{DownloadPool, Downloader};
            use stardust_core::modpack::actor::{GameDirActor, SyncDeps};
            use stardust_core::modpack::manifest::{ManifestApiMode, ManifestFetcher, ManifestSource as FetchSource};
            use stardust_core::modpack::sha_index::{load_managed, ShaIndexStore};
            use stardust_core::operations::OperationRegistry;
            

            let fs = Arc::new(FakeFileSystem::new());
            let paths = stardust_core::paths::DataPaths::new(PathBuf::from("data"));
            let key = stardust_core::paths::InstanceKey {
                server_id: "srv1".to_string(),
                build_key: "buildA".to_string(),
                loader: "fabric".to_string(),
            };
            let contents: Vec<(&str, &[u8])> = vec![
                ("mods/mod0.jar", b"content-zero"),
                ("mods/voxy.jar", b"voxy-bytes"),
                ("mods/distant_horizons.jar", b"dh-bytes"),
            ];
            let hash = |bytes: &[u8]| blake3::hash(bytes).to_hex().to_string();
            let manifest_json = serde_json::json!({
                "server_id": "srv1", "channel": "stable", "build_key": "buildA",
                "build_name": "Pack", "mc_version": "1.21.1", "loader": "fabric",
                "files": contents.iter().enumerate().map(|(i, (path, bytes))| {
                    let mod_id = match i {
                        1 => "voxy".to_string(),
                        2 => "distant_horizons".to_string(),
                        _ => format!("mod{i}"),
                    };
                    let mut file = serde_json::json!({
                        "mod_id": mod_id, "path": path, "size": bytes.len(),
                        "url": format!("https://cdn.example/{path}"),
                        "blake3": hash(bytes), "side": "both", "optional": true,
                        "enabled_by_default": true, "overwrite": true,
                    });
                    if i == 1 {
                        file["conflicts_with"] = serde_json::json!(["distant_horizons"]);
                    }
                    file
                }).collect::<Vec<_>>(),
                "profiles": [],
                "cdn_hosts": ["cdn.example"],
                "external_mod_policy": "audit_only",
            });
            let fake = FakeHttpClient::new();
            fake.add_route(
                "GET",
                "http://127.0.0.1:8080/manifest",
                200,
                vec![("content-type".to_string(), "application/json".to_string())],
                vec![serde_json::to_vec(&manifest_json).unwrap()],
            );
            for (path, bytes) in &contents {
                fake.add_route(
                    "GET",
                    &format!("https://cdn.example/{path}"),
                    200,
                    vec![],
                    vec![bytes.to_vec()],
                );
            }
            let resolver = FakeDnsResolver::new();
            resolver.add("cdn.example", vec!["93.184.216.34".parse().unwrap()]);
            let backend = Arc::new(BackendClient::new(
                Arc::new(fake.clone()),
                AllowlistPolicy {
                    allowed_hosts: vec!["127.0.0.1".to_string(), "cdn.example".to_string()],
                    allow_private_dev: true,
                },
                Arc::new(resolver),
            ));
            let online = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let fs_dyn: Arc<dyn stardust_core::ports::FileSystem> = fs.clone();
            let clock: Arc<dyn stardust_core::ports::clock::Clock> =
                Arc::new(ManualClock::new(1_000));
            let fetcher = Arc::new(ManifestFetcher::new(
                backend.clone(),
                fs_dyn.clone(),
                paths.clone(),
                clock.clone(),
                "http://127.0.0.1:8080".to_string(),
                Arc::new(ToggleTokenSource(online.clone())),
                ManifestApiMode::New,
            ));
            let journal_store: Arc<dyn stardust_core::ports::local_store::LocalStore> =
                Arc::new(InMemoryLocalStore::new());
            let registry = Arc::new(OperationRegistry::new(Arc::new(DeterministicIdGen::new(21))));
            let actor = GameDirActor::spawn_with_sync(
                fs_dyn.clone(),
                paths.clone(),
                SyncDeps {
                    fetcher: fetcher.clone(),
                    backend: backend.clone(),
                    sha_index: Arc::new(ShaIndexStore::new(journal_store.clone())),
                    pool: Arc::new(DownloadPool::new(2)),
                    clock: clock.clone(),
                    idgen: Arc::new(DeterministicIdGen::new(22)),
                    registry: registry.clone(),
                    logs: None,
                    settings: None,
                    journal_store: journal_store.clone(),
                },
            );
            let _ = Downloader::new(
                backend.clone(),
                fs_dyn.clone(),
                clock.clone(),
                Arc::new(DeterministicIdGen::new(23)),
                Arc::new(DownloadPool::new(2)),
            );
            let info = fetcher.fetch(&key, "stable").await.expect("первый fetch");
            let manifest = info.manifest.clone();
            let _ = actor.get_choices(&key, &manifest).await.unwrap();

            let instance_dir = paths.instance_dir(&key);
            fs.seed_file(instance_dir.join("mods/mod0.jar"), b"content-zero".to_vec());
            fs.seed_file(instance_dir.join("mods/mod1.jar.dis"), b"content-one".to_vec());

            let mut dirty = true;
            let mut readonly = false;
            let file_gets = |fake: &FakeHttpClient| {
                fake.requests()
                    .iter()
                    .filter(|r| r.url.contains("cdn.example"))
                    .count()
            };

            for event in &events {
                match event {
                    SyncEvent::Toggle(index, enabled) => {
                        let file = &manifest.files[index % manifest.files.len()];
                        let res = actor
                            .set_enabled(&key, file.mod_id.clone(), *enabled)
                            .await;
                        if readonly {
                            assert!(res.is_err(), "toggle при read-only обязан падать на persist");
                        } else {
                            res.expect("toggle по известному моду");
                            dirty = true;
                        }
                    }
                    SyncEvent::SyncNow => {
                        let before = file_gets(&fake);
                        let op = actor.sync_now(key.clone(), "stable".to_string()).await;
                        match op {
                            Ok(op) => {
                                let snap = wait_sync_finished(&registry, &op).await;
                                if readonly {
                                    assert_eq!(snap.state, "failed", "read-only синк обязан падать");
                                } else if snap.state == "succeeded" {
                                    if !dirty && online.load(std::sync::atomic::Ordering::SeqCst) {
                                        assert_eq!(
                                            file_gets(&fake),
                                            before,
                                            "повторный синк без изменений не должен качать"
                                        );
                                    }
                                    dirty = false;
                                }
                            }
                            Err(err) => {
                                assert!(readonly, "sync_now при доступной FS ошибся: {err:?}");
                            }
                        }
                    }
                    SyncEvent::CancelSync => {
                        if let Ok(op) = actor.sync_now(key.clone(), "stable".to_string()).await {
                            let _ = actor.cancel_sync(&op).await;
                            let _ = wait_sync_finished(&registry, &op).await;
                        }
                        dirty = true;
                    }
                    SyncEvent::NetworkLost => {
                        online.store(false, std::sync::atomic::Ordering::SeqCst);
                        // С живым кэшем — Cached; после CacheCorrupt кэша нет —
                        // честный NetworkTransient (не паника и не битые данные).
                        match fetcher.fetch(&key, "stable").await {
                            Ok(info) => assert_eq!(info.source, FetchSource::Cached),
                            Err(err) => assert_eq!(
                                err.kind,
                                stardust_core::error::ErrorKind::NetworkTransient
                            ),
                        }
                    }
                    SyncEvent::NetworkBack => {
                        online.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    SyncEvent::DiskFull(full) => {
                        readonly = *full;
                        fs.set_read_only(*full);
                    }
                    SyncEvent::CacheCorrupt => {
                        fs.seed_file(&paths.manifest_cache(&key), b"{broken".to_vec());
                    }
                }

                // После каждого шага: нет темпов, файлы только полные версии.
                for _ in 0..50 {
                    if !fs.keys().iter().any(|k| k.to_string_lossy().contains(".download-")) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
                assert!(
                    !fs.keys().iter().any(|k| k.to_string_lossy().contains(".download-")),
                    "остались .download-* темпы: {:?}",
                    fs.keys()
                );
                for (path, expected) in &contents {
                    for form in [path.to_string(), format!("{path}.dis")] {
                        if let Some(bytes) = fs.file_bytes(&instance_dir.join(&form)) {
                            assert_eq!(&bytes, expected, "частичный/битый файл {form}");
                        }
                    }
                }
                if !dirty && !readonly {
                    // После Done: managed == факт по хэшу.
                    let managed = load_managed(&*fs_dyn, &paths.managed_files(&key))
                        .await
                        .unwrap();
                    for (path, entry) in &managed {
                        let bytes = fs
                            .file_bytes(&instance_dir.join(path))
                            .unwrap_or_else(|| panic!("managed {path} отсутствует на диске"));
                        if let Some(expected) = &entry.blake3 {
                            assert_eq!(&blake3::hash(&bytes).to_hex().to_string(), expected);
                        }
                    }
                    for (path, _) in &contents {
                        for form in [path.to_string(), format!("{path}.dis")] {
                            if fs.file_bytes(&instance_dir.join(&form)).is_some() {
                                assert!(
                                    managed.contains_key(&form),
                                    "присутствующий файл {form} не в managed после Done"
                                );
                            }
                        }
                    }
                }
            }
        });
    }
}

// ---------- Launch-модель (Task 4, Step 7): ClickPlay/Cancel/KillGame ----------

#[derive(Debug, Clone, Copy)]
enum LaunchEvent {
    ClickPlay,
    Cancel,
    KillGame,
}

fn launch_event_strategy() -> impl Strategy<Value = LaunchEvent> {
    prop_oneof![
        Just(LaunchEvent::ClickPlay),
        Just(LaunchEvent::Cancel),
        Just(LaunchEvent::KillGame),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn launch_model_steps(events in prop::collection::vec(launch_event_strategy(), 1..=40usize)) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime для launch-модели");
        runtime.block_on(async {
            use sha1::{Digest as _, Sha1};
            use stardust_core::auth::session::SessionActor;
            use stardust_core::backend::{AllowlistPolicy, BackendClient};
            use stardust_core::downloader::{DownloadPool, Downloader};
            use stardust_core::java::catalog::{JavaCatalogEntry, JavaVendor};
            use stardust_core::java::resolver::JavaResolver;
            use stardust_core::minecraft::catalog::MinecraftCatalog;
            use stardust_core::minecraft::launch::{GameDirSyncPort, LaunchActor, LaunchDeps, LaunchRequestDomain, LaunchState};
            use stardust_core::minecraft::process_guard::ProcessGuard;
            use stardust_core::modpack::actor::{GameDirActor, SyncDeps};
            use stardust_core::modpack::manifest::{ManifestApiMode, ManifestFetcher};
            use stardust_core::modpack::sha_index::ShaIndexStore;
            use stardust_core::modpack::ModpackCore;
            use stardust_core::operations::OperationRegistry;
            use stardust_core::ports::clock::ManualClock;
            use stardust_core::ports::fake::{FakeDnsResolver, FakeHttpClient, FakeProcessRunner, InMemoryLocalStore, InMemorySecretStore};
            use stardust_core::ports::secret::SecretStore as _;
            use stardust_core::ports::FileSystem as _;
            use std::net::IpAddr;

            let sha1_hex = |bytes: &[u8]| Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
            let content_a = b"content-a";
            let manifest_json = serde_json::json!({
                "server_id": "srv1", "channel": "stable", "build_key": "buildA",
                "build_name": "Pack", "mc_version": "1.21.1", "loader": "fabric",
                "files": [{
                    "mod_id": "moda", "path": "mods/a.jar", "size": content_a.len(),
                    "url": "https://cdn.example/mods/a.jar",
                    "blake3": blake3::hash(content_a).to_hex().to_string(),
                    "side": "both", "optional": false, "enabled_by_default": true,
                    "overwrite": true,
                }, {
                    "mod_id": "voxy", "path": "mods/voxy.jar", "size": 11,
                    "url": "https://cdn.example/mods/voxy.jar",
                    "blake3": blake3::hash(b"voxy-bytes!").to_hex().to_string(),
                    "side": "both", "optional": false, "enabled_by_default": true,
                    "overwrite": true, "conflicts_with": ["distant_horizons"],
                }, {
                    "mod_id": "distant_horizons", "path": "mods/distant_horizons.jar", "size": 8,
                    "url": "https://cdn.example/mods/distant_horizons.jar",
                    "blake3": blake3::hash(b"dh-bytes").to_hex().to_string(),
                    "side": "both", "optional": false, "enabled_by_default": true,
                    "overwrite": true,
                }],
                "profiles": [], "cdn_hosts": ["cdn.example"],
                "external_mod_policy": "audit_only",
            });
            let fake = FakeHttpClient::new();
            let hdr = vec![("content-type".to_string(), "application/json".to_string())];
            fake.add_route("GET", "http://127.0.0.1:8080/manifest", 200, hdr.clone(), vec![serde_json::to_vec(&manifest_json).unwrap()]);
            fake.add_route("GET", "https://cdn.example/mods/a.jar", 200, vec![], vec![content_a.to_vec()]);
            fake.add_route("GET", "https://cdn.example/mods/voxy.jar", 200, vec![], vec![b"voxy-bytes!".to_vec()]);
            fake.add_route("GET", "https://cdn.example/mods/distant_horizons.jar", 200, vec![], vec![b"dh-bytes".to_vec()]);
            fake.add_route("GET", "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json", 200, hdr.clone(), vec![br#"{"versions":[{"id":"1.21.1","url":"https://piston-meta.mojang.com/v.json"}]}"#.to_vec()]);
            fake.add_route("GET", "https://piston-meta.mojang.com/v.json", 200, hdr.clone(), vec![br#"{"id":"1.21.1","mainClass":"Main","libraries":[],"assetIndex":{"url":"https://piston-data.mojang.com/assets.json"}}"#.to_vec()]);
            fake.add_route("GET", "https://piston-data.mojang.com/assets.json", 200, hdr.clone(), vec![br#"{"objects":{}}"#.to_vec()]);
            fake.add_route("GET", "https://meta.fabricmc.net/v2/versions/loader/1.21.1/0.16.9/profile/json", 200, vec![], vec![br#"{"mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9","url":"https://maven.fabricmc.net/"}]}"#.to_vec()]);
            for (url, content) in [
                ("https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar", b"fabric-loader-jar".as_slice()),
            ] {
                fake.add_route("GET", &format!("{url}.sha1"), 200, vec![], vec![sha1_hex(content).into_bytes()]);
                fake.add_route("GET", url, 200, vec![], vec![content.to_vec()]);
            }

            let fs = Arc::new(FakeFileSystem::new());
            let paths = DataPaths::new(PathBuf::from("data"));
            let key = stardust_core::paths::InstanceKey {
                server_id: "srv1".to_string(),
                build_key: "buildA".to_string(),
                loader: "fabric".to_string(),
            };
            let clock = ManualClock::new(1_000_000);
            let clock_dyn: Arc<dyn stardust_core::ports::clock::Clock> = Arc::new(clock.clone());
            let registry = Arc::new(OperationRegistry::new(Arc::new(DeterministicIdGen::new(41))));
            let resolver_dns = FakeDnsResolver::new();
            for host in ["cdn.example", "piston-meta.mojang.com", "piston-data.mojang.com", "libraries.minecraft.net", "maven.fabricmc.net", "meta.fabricmc.net", "api.adoptium.net"] {
                resolver_dns.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
            }
            let backend = Arc::new(BackendClient::new(
                Arc::new(fake.clone()),
                AllowlistPolicy {
                    allowed_hosts: vec![
                        "127.0.0.1".to_string(), "cdn.example".to_string(),
                        "piston-meta.mojang.com".to_string(), "piston-data.mojang.com".to_string(),
                        "libraries.minecraft.net".to_string(), "maven.fabricmc.net".to_string(), "meta.fabricmc.net".to_string(),
                        "api.adoptium.net".to_string(),
                    ],
                    allow_private_dev: true,
                },
                Arc::new(resolver_dns),
            ));
            let fs_dyn: Arc<dyn stardust_core::ports::FileSystem> = fs.clone();
            let journal_store: Arc<dyn stardust_core::ports::local_store::LocalStore> = Arc::new(InMemoryLocalStore::new());
            let pool = Arc::new(DownloadPool::new(4));
            let downloader = Arc::new(Downloader::new(
                backend.clone(), fs_dyn.clone(), clock_dyn.clone(),
                Arc::new(DeterministicIdGen::new(42)), pool.clone(),
            ));
            let secret = Arc::new(InMemorySecretStore::default());
            let session = SessionActor::spawn_with_store(
                secret.clone(), AuthApi::new(backend.clone()), fs_dyn.clone(), paths.clone(),
                clock_dyn.clone(), registry.clone(), Arc::new(InMemoryLocalStore::new()),
                Arc::new(DeterministicIdGen::new(43)), None,
            );
            let fetcher = Arc::new(ManifestFetcher::new(
                backend.clone(), fs_dyn.clone(), paths.clone(), clock_dyn.clone(),
                "http://127.0.0.1:8080".to_string(), Arc::new(session.clone()),
                ManifestApiMode::New,
            ));
            let modpack_actor = GameDirActor::spawn_with_sync(
                fs_dyn.clone(), paths.clone(),
                SyncDeps {
                    fetcher: fetcher.clone(), backend: backend.clone(),
                    sha_index: Arc::new(ShaIndexStore::new(journal_store.clone())),
                    pool: pool.clone(), clock: clock_dyn.clone(),
                    idgen: Arc::new(DeterministicIdGen::new(44)),
                    registry: registry.clone(), logs: None, settings: None,
                    journal_store: journal_store.clone(),
                },
            );
            let modpack = Arc::new(ModpackCore { actor: modpack_actor.clone(), fetcher: fetcher.clone() });
            let runner = Arc::new(FakeProcessRunner::new());
            runner.script_output("bin/java", "openjdk 21.0.3 Temurin");
            let java_bin = paths.java_runtime_dir("temurin", 21)
                .join(format!("bin/java{}", std::env::consts::EXE_SUFFIX));
            fs.seed_file(&java_bin, b"java".to_vec());
            let java = Arc::new(JavaResolver::with_catalog_entries(
                fs_dyn.clone(), downloader.clone(), paths.clone(), runner.clone(),
                vec![JavaCatalogEntry {
                    vendor: JavaVendor::Temurin, major: 21,
                    download_url: "https://api.adoptium.net/fake21".to_string(),
                    sha256: String::new(), known_bad_versions: Vec::new(),
                }],
                Vec::new(),
            ));
            let catalog = Arc::new(MinecraftCatalog::new(backend.clone(), downloader.clone(), fs_dyn.clone()));
            let guard = Arc::new(ProcessGuard::with_paths(
                Arc::new(InMemoryLocalStore::new()), fs_dyn.clone(), runner.clone(),
                clock_dyn.clone(), paths.clone(),
            ));
            let settings_actor = stardust_core::settings::SettingsActor::spawn(fs_dyn.clone(), paths.settings());
            let launch = LaunchActor::spawn(LaunchDeps {
                sync: Arc::new(GameDirSyncPort { actor: modpack_actor.clone() }),
                java, catalog, downloader,
                runner: runner.clone(), guard,
                settings: settings_actor,
                registry: registry.clone(), clock: clock_dyn.clone(),
                session: session.clone(), modpack,
                fs: fs_dyn.clone(), paths: paths.clone(), logs: None, diagnostics: None,
                agent: None,
                external: None,
            });
            // Сид сессии напрямую (как в inline-тестах launch).
            secret.set("session:current", r#"{"profile_id":"u1","generation":1}"#).await.unwrap();
            secret.set("session:u1:access:ygg", "YGG-TOKEN").await.unwrap();
            secret.set("session:u1:access:launcher", "YGG-TOKEN").await.unwrap();
            secret.set("session:u1:refresh:device", "REFRESH").await.unwrap();
            let cache = serde_json::json!({
                "profile_id": "u1", "generation": 1,
                "profile": {"profile_id": "u1", "username": "Steve", "banned": false},
                "access_expires_at_ms": {"ygg": 9999999999999i64, "launcher": 9999999999999i64},
            });
            fs.write_atomic(&paths.profile_cache(), &serde_json::to_vec(&cache).unwrap(), 0o600).await.unwrap();

            let wait_state = |want: LaunchState| {
                let launch = launch.clone();
                async move {
                    for _ in 0..600 {
                        let snap = launch.state().await;
                        if snap.state == want {
                            return snap;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    }
                    panic!("состояние не стало {want:?}: {:?}", launch.state().await);
                }
            };

            for event in &events {
                match event {
                    LaunchEvent::ClickPlay => {
                        let current = launch.state().await;
                        let res = launch.launch(LaunchRequestDomain {
                            instance_key: key.clone(),
                            channel: "stable".to_string(),
                        }).await;
                        if current.state.is_active() {
                            let err = res.expect_err("вторая игра параллельно запрещена");
                            assert_eq!(err.kind, ErrorKind::Busy);
                        } else {
                            res.expect("ClickPlay при свободном состоянии");
                            let snap = wait_state(LaunchState::Running).await;
                            // Voxy + Distant Horizons включены по умолчанию:
                            // запуск продолжается, но warning обязан присутствовать.
                            let manifest_now = fetcher
                                .state(&key)
                                .await
                                .unwrap()
                                .expect("кэш манифеста после синка")
                                .manifest;
                            let choices_now =
                                modpack_actor.get_choices(&key, &manifest_now).await.unwrap();
                            let both_on = choices_now.enabled.get("voxy").copied().unwrap_or(false)
                                && choices_now.enabled.get("distant_horizons").copied().unwrap_or(false);
                            if both_on {
                                assert!(
                                    snap.warnings.iter().any(|w| w.contains("voxy") && w.contains("distant_horizons")),
                                    "Running с конфликтом обязан нести warning: {snap:?}"
                                );
                            }
                        }
                    }
                    LaunchEvent::Cancel => {
                        let current = launch.state().await;
                        if current.state.is_active() {
                            let op = current.operation_id.clone().expect("активная операция");
                            launch.cancel(&op).await.expect("cancel активной игры");
                            // Watcher/фазы должны завершиться в Cancelled.
                            for _ in 0..600 {
                                let snap = launch.state().await;
                                if snap.state == LaunchState::Cancelled || snap.state == LaunchState::ExitedNormal {
                                    break;
                                }
                                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                            }
                            let snap = launch.state().await;
                            assert!(
                                snap.state == LaunchState::Cancelled || snap.state == LaunchState::ExitedNormal,
                                "после Cancel состояние обязано завершиться: {snap:?}"
                            );
                            assert_eq!(snap.pid, None);
                        }
                    }
                    LaunchEvent::KillGame => {
                        let current = launch.state().await;
                        if let Some(pid) = current.pid {
                            runner.complete(pid, stardust_core::ports::process::ExitStatus { code: Some(0), signal: None });
                            let _ = wait_state(LaunchState::ExitedNormal).await;
                        }
                    }
                }
                // Инварианты: никогда больше одной игры (состояние одно),
                // после терминального состояния pid пуст, темпов нет.
                for _ in 0..50 {
                    if !fs.keys().iter().any(|k| k.to_string_lossy().contains(".download-")) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
                assert!(
                    !fs.keys().iter().any(|k| k.to_string_lossy().contains(".download-")),
                    "остались .download-* темпы"
                );
                let snap = launch.state().await;
                if !snap.state.is_active() {
                    assert_eq!(snap.pid, None, "терминальное состояние без pid: {snap:?}");
                }
            }
        });
    }
}

// ---------- Update-модель (Task 6): UpdateAvailable-сценарий ----------

#[tokio::test(flavor = "multi_thread")]
async fn update_available_flow_model() {
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest as _, Sha256};
    use stardust_core::backend::{AllowlistPolicy, BackendClient};
    use stardust_core::downloader::DownloadPool;
    use stardust_core::ports::fake::{FakeDnsResolver, FakeHttpClient, FakeProcessRunner, InMemoryLocalStore};
    use stardust_core::ports::idgen::DeterministicIdGen;
    use stardust_core::ports::local_store::LocalStore as _;
    use stardust_core::update::actor::{UpdateActor, UpdateDeps, UpdateMode, UpdateState};
    use std::io::Write as _;

    let mut archive_buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut archive_buf));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("stardust-core", options).unwrap();
        zip.write_all(b"new-binary-v2").unwrap();
        zip.finish().unwrap();
    }
    let sha256_hex = |bytes: &[u8]| Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let dto_for = |channel: &str, version: &str, rollout: u32| {
        let dto = stardust_core::update::channel::UpdateManifestDto {
            version: version.to_string(),
            channel: channel.to_string(),
            url: "https://cdn.example/stardust-core.zip".to_string(),
            sha256: sha256_hex(&archive_buf),
            signature_hex: String::new(),
            min_protocol: "1".to_string(),
            rollout_percent: rollout,
            mandatory: false,
        };
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let signature = key.sign(stardust_core::update::channel::canonical_string(&dto).as_bytes());
        let mut signed = dto;
        signed.signature_hex = signature.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        signed
    };

    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/updates/stable",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![serde_json::to_vec(&dto_for("stable", "2.0.0", 100)).unwrap()],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/updates/canary",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![serde_json::to_vec(&dto_for("canary", "2.0.0", 0)).unwrap()],
    );
    fake.add_route("GET", "https://cdn.example/stardust-core.zip", 200, vec![], vec![archive_buf.clone()]);

    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let binary_path = paths.updates_dir().join("stardust-core");
    fs.seed_file(&binary_path, b"old-binary-v1".to_vec());
    let resolver = FakeDnsResolver::new();
    resolver.add("cdn.example", vec!["93.184.216.34".parse().unwrap()]);
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string(), "cdn.example".to_string()],
            allow_private_dev: true,
        },
        Arc::new(resolver),
    ));
    let store = Arc::new(InMemoryLocalStore::new());
    store.put("auth", "device_id", b"device-123").await.unwrap();
    let runner = Arc::new(FakeProcessRunner::new());
    runner.script_output("--version", "stardust-core 2.0.0");
    let settings = stardust_core::settings::SettingsActor::spawn(fs.clone(), paths.settings());
    let actor = UpdateActor::spawn(UpdateDeps {
        backend,
        fs: fs.clone(),
        paths: paths.clone(),
        runner,
        registry: Arc::new(OperationRegistry::new(Arc::new(DeterministicIdGen::new(61)))),
        clock: Arc::new(ManualClock::new(0)),
        idgen: Arc::new(DeterministicIdGen::new(62)),
        pool: Arc::new(DownloadPool::new(2)),
        store,
        settings: settings.clone(),
        binary_path: binary_path.clone(),
        current_version: "1.0.0".to_string(),
        base_url: "http://127.0.0.1:8080".to_string(),
        mode: UpdateMode::New,
        logs: None,
    });

    // UpdateAvailable (stable): check -> start -> binary replaced, prev saved.
    let info = actor.check().await.unwrap().expect("stable обновление доступно");
    assert_eq!(info.version, "2.0.0");
    let _op = actor.start().await.unwrap();
    for _ in 0..600 {
        if actor.state().await == UpdateState::Restarting {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(actor.state().await, UpdateState::Restarting);
    assert_eq!(fs.file_bytes(&binary_path).unwrap(), b"new-binary-v2");

    // RollbackUpdate: предыдущая версия возвращена.
    actor.rollback().await.unwrap();
    assert_eq!(actor.state().await, UpdateState::RolledBack);
    assert_eq!(fs.file_bytes(&binary_path).unwrap(), b"old-binary-v1");

    // Canary с rollout 0 не предлагается устройству.
    settings
        .patch(stardust_core::settings::SettingsPatchDomain {
            update_channel: Some("canary".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(actor.check().await.unwrap().is_none());
}
