use super::*;
use crate::modpack::manifest::{
    FileSide, LoaderKindDomain, ManifestDependency, ManifestFile, ManifestProfile,
};
use crate::ports::fake::{FakeFileSystem, FakeHttpClient};
use std::path::PathBuf;

pub(super) fn test_file(mod_id: &str, enabled_by_default: bool, platform: Option<bool>) -> ManifestFile {
    ManifestFile {
        mod_id: mod_id.to_string(),
        path: format!("mods/{mod_id}.jar"),
        url: String::new(),
        size: 1,
        blake3: Some("h".to_string()),
        sha1: None,
        side: FileSide::Both,
        optional: true,
        enabled_by_default,
        platform_enabled_by_default: platform,
        overwrite: true,
        conflicts_with: Vec::new(),
        dependencies: Vec::<ManifestDependency>::new(),
        profiles: Vec::new(),
    }
}

pub(super) fn test_manifest() -> Manifest {
    Manifest {
        server_id: "s1".to_string(),
        channel: "stable".to_string(),
        build_key: "b1".to_string(),
        build_name: "Pack".to_string(),
        mc_version: "1.21.1".to_string(),
        loader: LoaderKindDomain::Fabric,
        files: vec![
            test_file("mod1", false, Some(true)),
            test_file("mod2", true, None),
        ],
        profiles: vec![ManifestProfile {
            profile_id: "perf".to_string(),
            required_tags: Vec::new(),
        }],
        cdn_hosts: Vec::new(),
        external_mod_policy: crate::modpack::manifest::ExternalModPolicy::AuditOnly,
        block_rules: Vec::new(),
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

pub(super) fn test_actor(fs: Arc<FakeFileSystem>) -> GameDirActor {
    GameDirActor::spawn(fs, DataPaths::new(PathBuf::from("data")))
}

#[tokio::test]
pub(super) async fn toggle_persists_across_restart_and_generation_grows() {
    let fs = Arc::new(FakeFileSystem::new());
    let actor = test_actor(fs.clone());
    let key = test_key();
    let manifest = test_manifest();

    let defaults = actor.get_choices(&key, &manifest).await.unwrap();
    assert_eq!(defaults.enabled.get("mod1"), Some(&true), "platform default выигрывает");
    assert_eq!(defaults.enabled.get("mod2"), Some(&true));
    assert_eq!(defaults.generation, 0);

    let after1 = actor.set_enabled(&key, "mod1".to_string(), false).await.unwrap();
    assert_eq!(after1.generation, 1);
    let after2 = actor.set_enabled(&key, "mod2".to_string(), false).await.unwrap();
    assert_eq!(after2.generation, 2);

    let restarted = test_actor(fs);
    let loaded = restarted.get_choices(&key, &manifest).await.unwrap();
    assert_eq!(loaded.generation, 2);
    assert_eq!(loaded.enabled.get("mod1"), Some(&false));
    assert_eq!(loaded.enabled.get("mod2"), Some(&false));
}

#[tokio::test]
pub(super) async fn unknown_mod_is_not_found_and_state_unchanged() {
    let fs = Arc::new(FakeFileSystem::new());
    let actor = test_actor(fs);
    let key = test_key();
    let manifest = test_manifest();
    let _ = actor.get_choices(&key, &manifest).await.unwrap();

    let err = actor
        .set_enabled(&key, "ghost".to_string(), true)
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::NotFound);
    assert_eq!(err.code, "modpack.unknown_mod");
    let after = actor.get_choices(&key, &manifest).await.unwrap();
    assert_eq!(after.generation, 0, "generation не должна расти на ошибке");
}

#[tokio::test]
pub(super) async fn select_profile_persists_and_unknown_rejected() {
    let fs = Arc::new(FakeFileSystem::new());
    let actor = test_actor(fs.clone());
    let key = test_key();
    let manifest = test_manifest();
    let _ = actor.get_choices(&key, &manifest).await.unwrap();

    actor.select_profile(&key, "perf".to_string()).await.unwrap();
    assert_eq!(
        actor.selected_profile(&key).await.unwrap(),
        Some("perf".to_string())
    );
    let err = actor
        .select_profile(&key, "nope".to_string())
        .await
        .unwrap_err();
    assert_eq!(err.code, "modpack.unknown_profile");
    assert_eq!(
        actor.selected_profile(&key).await.unwrap(),
        Some("perf".to_string()),
        "неизвестный профиль не меняет состояние"
    );

    let restarted = test_actor(fs);
    assert_eq!(
        restarted.selected_profile(&key).await.unwrap(),
        Some("perf".to_string())
    );
}

pub(super) struct StubToken;

#[async_trait::async_trait]
impl crate::modpack::manifest::ManifestTokenSource for StubToken {
    async fn launcher_token(&self) -> crate::error::Result<Option<String>> {
        Ok(Some("tok".to_string()))
    }
}

pub(super) struct SyncHarness {
    pub(super) actor: GameDirActor,
    pub(super) pool: Arc<crate::downloader::DownloadPool>,
    pub(super) journal_store: Arc<dyn crate::ports::local_store::LocalStore>,
    pub(super) sha: Arc<crate::modpack::sha_index::ShaIndexStore>,
    pub(super) registry: Arc<crate::operations::OperationRegistry>,
}

pub(super) fn sync_manifest(contents: &[(&str, &[u8])]) -> Manifest {
    let mut manifest = test_manifest();
    manifest.files = contents
        .iter()
        .enumerate()
        .map(|(i, (name, bytes))| {
            let mut f = test_file(&format!("mod{i}"), true, None);
            f.path = format!("mods/{name}.jar");
            f.url = format!("https://cdn.example/{}", f.path);
            f.size = bytes.len() as u64;
            f.blake3 = Some(blake3::hash(bytes).to_hex().to_string());
            f
        })
        .collect();
    manifest
}

pub(super) fn sync_harness(
    fake: FakeHttpClient,
    fs: Arc<FakeFileSystem>,
    manifest: &Manifest,
) -> SyncHarness {
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::downloader::DownloadPool;
    use crate::modpack::manifest::{ManifestApiMode, ManifestFetcher};
    use crate::modpack::sha_index::ShaIndexStore;
    use crate::operations::OperationRegistry;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, InMemoryLocalStore};
    use crate::ports::idgen::DeterministicIdGen;

    let _ = manifest;
    let paths = DataPaths::new(PathBuf::from("data"));
    let resolver = FakeDnsResolver::new();
    resolver.add("cdn.example", vec!["93.184.216.34".parse().unwrap()]);
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["cdn.example".to_string(), "127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(resolver),
    ));
    let clock: Arc<dyn crate::ports::clock::Clock> =
        Arc::new(ManualClock::new(1_000));
    let pool = Arc::new(DownloadPool::new(1));
    let journal_store: Arc<dyn crate::ports::local_store::LocalStore> =
        Arc::new(InMemoryLocalStore::new());
    let sha = Arc::new(ShaIndexStore::new(journal_store.clone()));
    let fetcher = Arc::new(ManifestFetcher::new(
        backend.clone(),
        fs.clone(),
        paths.clone(),
        clock.clone(),
        "http://127.0.0.1:8080".to_string(),
        Arc::new(StubToken),
        ManifestApiMode::New,
    ));
    let registry = Arc::new(OperationRegistry::new(Arc::new(DeterministicIdGen::new(4))));
    let actor = GameDirActor::spawn_with_sync(
        fs.clone(),
        paths.clone(),
        SyncDeps {
            fetcher,
            backend,
            sha_index: sha.clone(),
            pool: pool.clone(),
            clock,
            idgen: Arc::new(DeterministicIdGen::new(3)),
            registry: registry.clone(),
            logs: None,
            settings: None,
            journal_store: journal_store.clone(),
        },
    );
    SyncHarness { actor, pool, journal_store, sha, registry }
}

pub(super) fn manifest_route_json(manifest: &Manifest) -> Vec<u8> {
    serde_json::to_vec(manifest).unwrap()
}

pub(super) async fn wait_op(registry: &crate::operations::OperationRegistry, op: &str) -> crate::operations::OperationSnapshotDomain {
    for _ in 0..600 {
        if let Some(snap) = registry.snapshot(op) {
            if snap.state != "running" {
                return snap;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("операция {op} не завершилась");
}
