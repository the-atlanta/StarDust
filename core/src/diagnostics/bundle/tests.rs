use super::*;
use crate::minecraft::crash_detect::{classify_exit, ExitInput, LaunchOutcome};
use crate::ports::fake::FakeFileSystem;
use std::io::Read as _;
use std::path::PathBuf;

fn fixture(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/crash_logs")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("фикстура {rel}: {e}"))
}

fn lines_of(rel: &str) -> Vec<String> {
    fixture(rel).lines().map(|l| l.to_string()).collect()
}

fn test_env() -> BundleEnv {
    BundleEnv {
        os: "macos".to_string(),
        java_version: "21.0.3".to_string(),
        mc_version: "1.21.1".to_string(),
        loader: "fabric".to_string(),
        mods: vec!["sodium".to_string()],
        choices: vec![("sodium".to_string(), true)],
        manifest_cache_blake3: "abc".to_string(),
        server_id: "srv1".to_string(),
        exit_code: Some(1),
    }
}

#[test]
fn fatal_overrides_shutdown_epilog() {
    let outcome = classify_exit(&ExitInput {
        exit_code: Some(1),
        signal: Some(11),
        log_tail: lines_of("fatal_shutdown/latest.log"),
        fresh_crash_report_mtime_ms: None,
        started_at_ms: 100_000,
    });
    assert!(matches!(outcome, LaunchOutcome::Crashed { .. }), "{outcome:?}");
    // И маркер без сигнала тоже краш, даже при exit 0.
    let marker_only = classify_exit(&ExitInput {
        exit_code: Some(0),
        signal: None,
        log_tail: lines_of("fatal_shutdown/latest.log"),
        fresh_crash_report_mtime_ms: None,
        started_at_ms: 100_000,
    });
    assert!(matches!(marker_only, LaunchOutcome::Crashed { .. }));
}

#[test]
fn stale_crash_report_not_attributed() {
    let _report = fixture("stale_report/crash-report.txt");
    assert!(!artifact_is_fresh(100_000, 80_000), "старый артефакт не свежий");
    assert!(artifact_is_fresh(100_000, 99_000));
    let outcome = classify_exit(&ExitInput {
        exit_code: Some(0),
        signal: None,
        log_tail: lines_of("clean_shutdown/latest.log"),
        fresh_crash_report_mtime_ms: Some(80_000),
        started_at_ms: 100_000,
    });
    assert_eq!(outcome, LaunchOutcome::Normal);
}

#[test]
fn fingerprint_stable_for_same_stack() {
    let log_a = b"[10:00:01] [main/INFO]: boom at net.minecraft.client.Minecraft.run(Minecraft.java:100) pc=0x00007f8c1a2b3c4d\njava.lang.NullPointerException\n\tat com.example.Mod.init(Mod.java:42)";
    let log_b = b"[23:59:59] [main/INFO]: boom at net.minecraft.client.Minecraft.run(Minecraft.java:100) pc=0x00007f0000000abc\njava.lang.NullPointerException\n\tat com.example.Mod.init(Mod.java:42)";
    let mods = vec!["sodium".to_string()];
    let fp_a = crash_fingerprint(log_a, &mods);
    let fp_b = crash_fingerprint(log_b, &mods);
    assert!(!fp_a.is_empty());
    assert_eq!(fp_a, fp_b, "один стек при разных адресах/времени — один отпечаток");
    let fp_other_mods = crash_fingerprint(log_a, &["other-mod".to_string()]);
    assert_ne!(fp_a, fp_other_mods);
}

#[tokio::test]
async fn support_bundle_contains_no_secrets() {
    use crate::diagnostics::queue::PendingQueues;
    use crate::diagnostics::telemetry::TelemetryUploader;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::InMemoryLocalStore;
    use crate::paths::DataPaths;
    use std::io::Read as _;

    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    // Токены в core-логе (сырой файл в обход LogHub-редакции) и в
    // degraded-секрет-файле — бандл не должен содержать ни одного.
    fs.seed_file(
        &paths.core_log(),
        b"started token=SECRET-TOKEN-123 access_token=REFRESH-SECRET-9 ok\n".to_vec(),
    );
    fs.seed_file(
        &paths.session_dir().join("secrets.json"),
        br#"{"session:u1:access:ygg":"SECRET-TOKEN-123"}"#.to_vec(),
    );
    let queues = PendingQueues::new(Arc::new(InMemoryLocalStore::new()));
    let backend = Arc::new(crate::backend::BackendClient::new(
        Arc::new(crate::ports::fake::FakeHttpClient::new()),
        crate::backend::AllowlistPolicy { allowed_hosts: vec!["127.0.0.1".to_string()], allow_private_dev: true },
        Arc::new(crate::ports::fake::FakeDnsResolver::new()),
    ));
    let telemetry = TelemetryUploader::new(
        Arc::new(InMemoryLocalStore::new()),
        backend,
        Arc::new(ManualClock::new(0)),
    );
    let dest = PathBuf::from("diagnostics/support.zip");
    build_support_bundle(fs.clone(), &paths, &dest, &queues, &telemetry)
        .await
        .unwrap();
    let zip_bytes = fs.file_bytes(&dest).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&zip_bytes)).unwrap();
    let mut all_text = String::new();
    let mut entry_names = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        entry_names.push(entry.name().to_string());
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).unwrap();
        all_text.push_str(&String::from_utf8_lossy(&buf));
    }
    assert!(!all_text.contains("SECRET-TOKEN-123"), "токен утёк в support-bundle: {all_text}");
    assert!(!all_text.contains("REFRESH-SECRET-9"), "refresh утёк в support-bundle");
    assert!(entry_names.contains(&"env.json".to_string()), "entries={entry_names:?}");
    assert!(all_text.contains("\"pending_crashes\""), "env.json со счётчиками: {all_text}");
    assert!(all_text.contains("\"telemetry_queue\""));
}

#[tokio::test]
async fn bundle_respects_size_caps() {
    let fs = Arc::new(FakeFileSystem::new());
    let mut latest = vec![b'x'; 1_000_000];
    latest.extend_from_slice(b"TAIL-MARKER-END");
    let artifacts = CrashArtifacts {
        latest_log_tail: latest,
        crash_reports: Vec::new(),
        debug_log: None,
        hs_err: Vec::new(),
        env: test_env(),
    };
    let dest = PathBuf::from("diagnostics/crash.zip");
    build_crash_bundle(fs.clone(), &artifacts, &dest).await.unwrap();
    let zip_bytes = fs.file_bytes(&dest).unwrap();
    assert!(zip_bytes.len() as u64 <= PENDING_BUNDLE_MAX_BYTES);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&zip_bytes)).unwrap();
    let mut entry = archive.by_name("latest.log").unwrap();
    let mut content = Vec::new();
    entry.read_to_end(&mut content).unwrap();
    assert_eq!(content.len(), LATEST_LOG_TAIL_BYTES);
    assert!(content.ends_with(b"TAIL-MARKER-END"));
}
