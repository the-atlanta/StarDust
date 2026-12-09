use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::diagnostics::bundle::{BundleEnv, CrashArtifacts};
use crate::diagnostics::queue::{PendingCrash, PendingSession};
use crate::minecraft::crash_detect::ExitInput;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, InMemoryLocalStore, InMemorySecretStore};
use crate::ports::secret::SecretStore as _;
use std::path::PathBuf;

struct StubToken;
#[async_trait::async_trait]
impl crate::modpack::manifest::ManifestTokenSource for StubToken {
    async fn launcher_token(&self) -> Result<Option<String>> {
        Ok(Some("tok".to_string()))
    }
}

fn harness(fake: FakeHttpClient, fs: Arc<FakeFileSystem>) -> (CrashCollector, Arc<PendingQueues>, Arc<ManualClock>) {
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ));
    let queues = Arc::new(PendingQueues::new(Arc::new(InMemoryLocalStore::new())));
    let clock = Arc::new(ManualClock::new(1_000_000));
    let telemetry = Arc::new(TelemetryUploader::with_uplink(
        Arc::new(InMemoryLocalStore::new()),
        backend.clone(),
        clock.clone(),
        "http://127.0.0.1:8080".to_string(),
        crate::diagnostics::telemetry::TelemetryMode::New,
    ));
    let collector = CrashCollector::new(
        queues.clone(),
        fs,
        DataPaths::new(PathBuf::from("data")),
        telemetry,
    )
    .with_clock(clock.clone())
    .with_uplink(
        backend,
        "http://127.0.0.1:8080".to_string(),
        DiagnosticsMode::New,
        Arc::new(StubToken),
    );
    (collector, queues, clock)
}

fn crash_record(id: &str, bundle: &str) -> PendingCrash {
    PendingCrash {
        crash_id: id.to_string(),
        fingerprint: "fp1".to_string(),
        instance_key: "srv1/b1/fabric".to_string(),
        created_at_ms: 1_000_000,
        attempts: 0,
        next_retry_at_ms: 0,
        state: PendingState::Queued,
        bundle_path: PathBuf::from(bundle),
        server_id: "srv1".to_string(),
    }
}

#[tokio::test]
async fn kill_mid_drain_delivers_exactly_once_after_mark() {
    let fake = FakeHttpClient::new();
    fake.add_route_sequence(
        "POST",
        "http://127.0.0.1:8080/crashes",
        vec![
            (200, vec![], vec![b"ok".to_vec()]),
            (200, vec![], vec![b"ok".to_vec()]),
        ],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let (collector, queues, _clock) = harness(fake.clone(), fs.clone());
    fs.seed_file(PathBuf::from("data/diagnostics/crashes/c1.zip"), b"zip-bytes".to_vec());
    queues.enqueue_crash(crash_record("c1", "data/diagnostics/crashes/c1.zip")).await.unwrap();

    collector.set_fail_before_mark(true);
    let err = collector.drain_crashes().await.unwrap_err();
    assert_eq!(err.code, "test.kill_before_mark");
    assert_eq!(fake.requests().len(), 1, "сервер принял краш до kill");
    assert_eq!(queues.list_crashes().await.unwrap()[0].state, PendingState::Queued);

    collector.set_fail_before_mark(false);
    let report = collector.drain_crashes().await.unwrap();
    assert_eq!(report.crashes_sent, 1);
    let ids: Vec<String> = fake
        .requests()
        .iter()
        .filter(|r| r.url.ends_with("/crashes"))
        .filter_map(|r| {
            r.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("x-crash-id"))
                .map(|(_, v)| v.clone())
        })
        .collect();
    assert_eq!(ids, vec!["c1".to_string(), "c1".to_string()], "тот же crash_id при повторной доставке");
    assert_eq!(queues.list_crashes().await.unwrap()[0].state, PendingState::Delivered);

    let third = collector.drain_crashes().await.unwrap();
    assert_eq!(third.crashes_sent, 0);
    assert_eq!(
        fake.requests().iter().filter(|r| r.url.ends_with("/crashes")).count(),
        2,
        "третий drain ничего не шлёт"
    );
}

#[tokio::test]
async fn kill_mid_session_drain_redelivers_same_session() {
    let fake = FakeHttpClient::new();
    fake.add_route_sequence(
        "POST",
        "http://127.0.0.1:8080/sessions",
        vec![
            (200, vec![], vec![b"ok".to_vec()]),
            (200, vec![], vec![b"ok".to_vec()]),
        ],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let (collector, queues, _clock) = harness(fake.clone(), fs);
    queues
        .enqueue_session(PendingSession {
            session_id: "sess-1".to_string(),
            profile_id: None,
            instance_key: "srv1/b1/fabric".to_string(),
            server_id: "srv1".to_string(),
            duration_s: 60,
            ended_at_ms: 2_000_000,
            attempts: 0,
            state: PendingState::Queued,
        })
        .await
        .unwrap();
    collector.set_fail_before_mark(true);
    assert!(collector.drain_sessions().await.is_err());
    collector.set_fail_before_mark(false);
    let report = collector.drain_sessions().await.unwrap();
    assert_eq!(report.sessions_sent, 1);
    let count = fake.requests().iter().filter(|r| r.url.ends_with("/sessions")).count();
    assert_eq!(count, 2);
    let bodies: Vec<String> = fake
        .requests()
        .iter()
        .filter(|r| r.url.ends_with("/sessions"))
        .map(|r| String::from_utf8_lossy(&r.body).into_owned())
        .collect();
    assert!(bodies.iter().all(|b| b.contains("sess-1")), "{bodies:?}");
    assert_eq!(collector.drain_sessions().await.unwrap().sessions_sent, 0);
}

#[tokio::test]
async fn recovery_without_token_queues_pending_session() {
    let queues = PendingQueues::new(Arc::new(InMemoryLocalStore::new()));
    let secret = InMemorySecretStore::default();
    let recovered = RecoveredSession {
        session_id: "sess-9".to_string(),
        instance_key: "srv1/b1/fabric".to_string(),
        pid: 4242,
        launched_at_ms: 120_000,
        last_heartbeat_ms: 840_000,
    };
    let pending = recover_session_to_pending(recovered, &queues, &secret).await.unwrap();
    assert_eq!(pending.profile_id, None);
    assert!((718..=722).contains(&pending.duration_s), "duration={}", pending.duration_s);
    assert_eq!(pending.server_id, "srv1");

    // После «логина» drain отправляет её ровно один раз.
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/sessions",
        200,
        vec![],
        vec![b"ok".to_vec()],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let (collector, queues2, _clock) = harness(fake.clone(), fs);
    // Переносим запись в очереди коллектора тем же стором нельзя (разные
    // инстансы) — вместо этого проверяем drain на тех же очередях через
    // новый collector с теми же queues.
    let _ = queues2;
    let collector2 = CrashCollector::new(
        Arc::new(queues.clone()),
        Arc::new(FakeFileSystem::new()),
        DataPaths::new(PathBuf::from("data")),
        Arc::new(TelemetryUploader::new(
            Arc::new(InMemoryLocalStore::new()),
            Arc::new(BackendClient::new(
                Arc::new(fake.clone()),
                AllowlistPolicy { allowed_hosts: vec!["127.0.0.1".to_string()], allow_private_dev: true },
                Arc::new(FakeDnsResolver::new()),
            )),
            Arc::new(ManualClock::new(0)),
        )),
    )
    .with_uplink(
        Arc::new(BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy { allowed_hosts: vec!["127.0.0.1".to_string()], allow_private_dev: true },
            Arc::new(FakeDnsResolver::new()),
        )),
        "http://127.0.0.1:8080".to_string(),
        DiagnosticsMode::New,
        Arc::new(StubToken),
    );
    let _ = collector;
    let report = collector2.drain_sessions().await.unwrap();
    assert_eq!(report.sessions_sent, 1);
    assert_eq!(collector2.drain_sessions().await.unwrap().sessions_sent, 0);
    assert_eq!(fake.requests().iter().filter(|r| r.url.ends_with("/sessions")).count(), 1);
}

#[tokio::test]
async fn maybe_collect_drops_oversized_bundle() {
    let fs = Arc::new(FakeFileSystem::new());
    let (collector, queues, _clock) = harness(FakeHttpClient::new(), fs.clone());
    let big_report = PathBuf::from("instance/crash-reports/big.txt");
    fs.seed_file(&big_report, vec![b'x'; 7 * 1024 * 1024 + 1]);
    let artifacts = CrashArtifacts {
        latest_log_tail: b"SIGSEGV boom".to_vec(),
        crash_reports: vec![big_report],
        debug_log: None,
        hs_err: Vec::new(),
        env: BundleEnv {
            os: "macos".to_string(),
            java_version: "21".to_string(),
            mc_version: "1.21.1".to_string(),
            loader: "fabric".to_string(),
            mods: Vec::new(),
            choices: Vec::new(),
            manifest_cache_blake3: String::new(),
            server_id: "srv1".to_string(),
            exit_code: None,
        },
    };
    let exit = ExitInput {
        exit_code: Some(1),
        signal: Some(11),
        log_tail: vec!["SIGSEGV".to_string()],
        fresh_crash_report_mtime_ms: None,
        started_at_ms: 999_000,
    };
    let key = crate::paths::InstanceKey {
        server_id: "srv1".to_string(),
        build_key: "b1".to_string(),
        loader: "fabric".to_string(),
    };
    let record = collector
        .maybe_collect("sess-1", &key, &exit, artifacts)
        .await
        .unwrap()
        .expect("запись создана");
    assert_eq!(record.state, PendingState::Dropped);
    let listed = queues.list_crashes().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].state, PendingState::Dropped);
}
