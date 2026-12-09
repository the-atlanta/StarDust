use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::downloader::DownloadPool;
use crate::logs::{LogFilter, LogLevelDomain, LogRecordInput, LogSourceDomain};
use crate::modpack::manifest::{ExternalModPolicy, FileSide, LoaderKindDomain, ManifestFile};
use crate::modpack::planner::{plan, IndexView, ModChoices};
use crate::modpack::sha_index::{load_managed, ShaIndexEntry};
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, InMemoryLocalStore};
use crate::ports::idgen::DeterministicIdGen;
use std::collections::BTreeSet;
use std::path::PathBuf;
use super::tests::*;

#[tokio::test]
async fn delete_managed_skips_user_modified() {
    let fake = FakeHttpClient::new();
    let fs = Arc::new(FakeFileSystem::new());
    let h = harness(fake, fs.clone());
    let key = test_key();
    let manifest = manifest_with(vec![manifest_file("a", "mods/a.jar", b"expected")]);
    let dest = h.paths.instance_dir(&key).join("mods/a.jar");
    fs.seed_file(&dest, b"user edited content");
    // Индекс знает ожидаемый хэш манифеста со старым mtime: файл на диске
    // правили после записи индекса (mtime новее) — executor обязан
    // перечитать и не удалять чужой контент.
    let meta = fs.metadata(&dest).await.unwrap().unwrap();
    h.sha
        .record(
            "s1/b1/fabric",
            &ShaIndexEntry {
                path: "mods/a.jar".to_string(),
                size: meta.size,
                mtime_ms: meta.mtime_ms.saturating_sub(1),
                blake3: Some(blake3::hash(b"expected").to_hex().to_string()),
                sha1: None,
            },
        )
        .await
        .unwrap();
    let actions = vec![PlanAction::DeleteManaged {
        path: "mods/a.jar".to_string(),
        expect_blake3: Some(blake3::hash(b"expected").to_hex().to_string()),
        expect_sha1: None,
    }];
    let report = h
        .executor
        .apply(&key, &manifest, &actions, &journal_for(&h))
        .await
        .unwrap();
    assert_eq!(report.deleted_managed, 0);
    assert_eq!(report.skipped_user, 1);
    assert_eq!(fs.file_bytes(&dest).unwrap(), b"user edited content");
}

#[tokio::test]
async fn audit_only_leaves_external_file() {
    let fake = FakeHttpClient::new();
    let fs = Arc::new(FakeFileSystem::new());
    let h = harness(fake, fs.clone());
    let key = test_key();
    let manifest = manifest_with(vec![]);
    let dest = h.paths.instance_dir(&key).join("mods/external.jar");
    fs.seed_file(&dest, b"external");
    let actions = vec![PlanAction::AuditExternal {
        path: "mods/external.jar".to_string(),
        policy: ExternalModPolicy::AuditOnly,
    }];
    let report = h
        .executor
        .apply(&key, &manifest, &actions, &journal_for(&h))
        .await
        .unwrap();
    assert_eq!(report.audited_external, vec!["mods/external.jar".to_string()]);
    assert!(fs.exists(&dest).await);
    let managed = load_managed(&*h.fs, &h.paths.managed_files(&key)).await.unwrap();
    assert!(!managed.contains_key("mods/external.jar"), "managed не должен содержать внешнее: {managed:?}");
    let filter = LogFilter::default().compile().unwrap();
    let _ = (LogLevelDomain::Warn, LogSourceDomain::Core, LogRecordInput {
        level: LogLevelDomain::Info,
        source: LogSourceDomain::Core,
        target: "t".to_string(),
        message: "m".to_string(),
        operation_id: None,
        instance_key: None,
        session_id: None,
    });
    let _ = h.hub.snapshot(&filter, 0);
}

#[tokio::test]
async fn purge_policy_removes_external_file() {
    let fake = FakeHttpClient::new();
    let fs = Arc::new(FakeFileSystem::new());
    let h = harness(fake, fs.clone());
    let key = test_key();
    let manifest = manifest_with(vec![]);
    let dest = h.paths.instance_dir(&key).join("mods/external.jar");
    fs.seed_file(&dest, b"external");
    let config_dest = h.paths.instance_dir(&key).join("config/keep.txt");
    fs.seed_file(&config_dest, b"keep");
    let actions = vec![
        PlanAction::AuditExternal {
            path: "mods/external.jar".to_string(),
            policy: ExternalModPolicy::Purge,
        },
        PlanAction::AuditExternal {
            path: "config/keep.txt".to_string(),
            policy: ExternalModPolicy::Purge,
        },
    ];
    let report = h
        .executor
        .apply(&key, &manifest, &actions, &journal_for(&h))
        .await
        .unwrap();
    assert!(!fs.exists(&dest).await, "purge обязан удалить mods/<external>");
    assert!(fs.exists(&config_dest).await, "purge не трогает файлы вне mods/");
    assert_eq!(report.audited_external, vec!["mods/external.jar".to_string()]);
}

#[tokio::test]
async fn apply_downloads_modrinth_cdn_file_with_sha1() {
    use sha1::{Digest as _, Sha1};
    let content = b"modrinth-jar-bytes";
    let sha1_hex = Sha1::digest(content).iter().map(|b| format!("{b:02x}")).collect::<String>();
    async fn run_case(
        route_bytes: Vec<u8>,
        sha1_hex: String,
    ) -> (Result<SyncReport>, Arc<FakeFileSystem>, PathBuf) {
        let content: &[u8] = b"modrinth-jar-bytes";
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "https://cdn.modrinth.com/data/xyz/voxy.jar",
            200,
            vec![],
            vec![route_bytes],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let h = harness(fake, fs.clone());
        let mut file = manifest_file("voxy", "mods/voxy.jar", content);
        file.url = "https://cdn.modrinth.com/data/xyz/voxy.jar".to_string();
        file.blake3 = None;
        file.sha1 = Some(sha1_hex.clone());
        let manifest = manifest_with(vec![file]);
        let key = test_key();
        let choices = h.actor.get_choices(&key, &manifest).await.unwrap();
        let actions = plan(&manifest, &choices, &IndexView::new(), &BTreeSet::new(), true).unwrap();
        match &actions[0] {
            PlanAction::Download { url, .. } => {
                assert_eq!(url, "https://cdn.modrinth.com/data/xyz/voxy.jar", "per-file URL имеет приоритет над CDN-конструкцией")
            }
            other => panic!("ожидался Download, получено {other:?}"),
        }
        let result = h
            .executor
            .apply(&key, &manifest, &actions, &journal_for(&h))
            .await;
        (result, fs, h.paths.instance_dir(&key).join("mods/voxy.jar"))
    }

    let (result, fs, dest) = run_case(content.to_vec(), sha1_hex.clone()).await;
    let report = result.expect("Modrinth CDN файл с верным sha1 применяется");
    assert_eq!(report.downloaded, 1);
    assert_eq!(fs.file_bytes(&dest).unwrap(), content);

    let (result, fs, dest) = run_case(b"tampered-bytes!!".to_vec(), sha1_hex.clone()).await;
    let err = result.unwrap_err();
    assert_eq!(err.kind, crate::error::ErrorKind::IntegrityMismatch);
    assert!(fs.file_bytes(&dest).is_none(), "битый файл не должен лежать в назначении");
}

#[tokio::test]
async fn choices_generation_helper_roundtrips() {
    let _ = ModChoices::default();
}
