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

pub(super) fn manifest_file(mod_id: &str, path: &str, content: &[u8]) -> ManifestFile {
    ManifestFile {
        mod_id: mod_id.to_string(),
        path: path.to_string(),
        url: format!("https://cdn.example/{path}"),
        size: content.len() as u64,
        blake3: Some(blake3::hash(content).to_hex().to_string()),
        sha1: None,
        side: FileSide::Both,
        optional: false,
        enabled_by_default: true,
        platform_enabled_by_default: None,
        overwrite: true,
        conflicts_with: Vec::new(),
        dependencies: Vec::new(),
        profiles: Vec::new(),
    }
}

pub(super) fn manifest_with(files: Vec<ManifestFile>) -> Manifest {
    Manifest {
        server_id: "s1".to_string(),
        channel: "stable".to_string(),
        build_key: "b1".to_string(),
        build_name: "Pack".to_string(),
        mc_version: "1.21.1".to_string(),
        loader: LoaderKindDomain::Fabric,
        files,
        profiles: Vec::new(),
        cdn_hosts: vec!["cdn.example".to_string()],
        external_mod_policy: ExternalModPolicy::AuditOnly,
        jvm_policy: None,
    }
}

pub(super) fn test_key() -> InstanceKey {
    InstanceKey {
        server_id: "s1".to_string(),
        build_key: "b1".to_string(),
        loader: "fabric".to_string(),
    }
}

pub(super) struct Harness {
    pub(super) executor: SyncExecutor,
    pub(super) fs: Arc<FakeFileSystem>,
    pub(super) paths: DataPaths,
    pub(super) sha: Arc<ShaIndexStore>,
    pub(super) actor: GameDirActor,
    pub(super) hub: Arc<LogHub>,
    pub(super) store: Arc<InMemoryLocalStore>,
}

pub(super) fn harness(fake: FakeHttpClient, fs: Arc<FakeFileSystem>) -> Harness {
    let paths = DataPaths::new(PathBuf::from("data"));
    let store = Arc::new(InMemoryLocalStore::new());
    let sha = Arc::new(ShaIndexStore::new(store.clone()));
    let resolver = FakeDnsResolver::new();
    resolver.add("cdn.example", vec!["93.184.216.34".parse().unwrap()]);
    resolver.add("cdn.modrinth.com", vec!["93.184.216.34".parse().unwrap()]);
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["cdn.example".to_string(), "cdn.modrinth.com".to_string()],
            allow_private_dev: false,
        },
        Arc::new(resolver),
    ));
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_000));
    let downloader = Arc::new(Downloader::new(
        backend,
        fs.clone(),
        clock.clone(),
        Arc::new(DeterministicIdGen::new(5)),
        Arc::new(DownloadPool::new(2)),
    ));
    let actor = GameDirActor::spawn(fs.clone(), paths.clone());
    let hub = Arc::new(LogHub::new(
        Arc::new(ManualClock::new(1_000)),
        fs.clone(),
        PathBuf::from("logs/core.log"),
    ));
    let executor = SyncExecutor::new(
        downloader,
        fs.clone(),
        paths.clone(),
        sha.clone(),
        actor.clone(),
        clock,
        Some(hub.clone()),
        Arc::new(crate::operations::OperationRegistry::new(Arc::new(
            DeterministicIdGen::new(1),
        ))),
    );
    Harness { executor, fs, paths, sha, actor, hub, store }
}

pub(super) fn journal_for(h: &Harness) -> SyncJournal {
    SyncJournal::new(h.store.clone(), &test_key(), "op-test")
}

#[tokio::test]
async fn apply_downloads_and_records_managed() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://cdn.example/mods/a.jar",
        200,
        vec![],
        vec![b"hello-a".to_vec()],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let h = harness(fake, fs.clone());
    let key = test_key();
    let manifest = manifest_with(vec![manifest_file("a", "mods/a.jar", b"hello-a")]);
    let choices = h.actor.get_choices(&key, &manifest).await.unwrap();
    let actions = plan(&manifest, &choices, &IndexView::new(), &BTreeSet::new(), true).unwrap();
    assert_eq!(actions.len(), 1);

    let report = h
        .executor
        .apply(&key, &manifest, &actions, &journal_for(&h))
        .await
        .unwrap();
    assert_eq!(report.downloaded, 1);
    let dest = h.paths.instance_dir(&key).join("mods/a.jar");
    assert_eq!(fs.file_bytes(&dest).unwrap(), b"hello-a");

    let managed = load_managed(&*h.fs, &h.paths.managed_files(&key)).await.unwrap();
    assert!(managed.contains_key("mods/a.jar"), "managed: {managed:?}");
    assert!(h.sha.lookup("s1/b1/fabric", "mods/a.jar").await.unwrap().is_some());
}
