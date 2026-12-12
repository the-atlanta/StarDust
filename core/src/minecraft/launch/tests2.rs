use super::*;
use crate::auth::session::SessionActor;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::downloader::{DownloadPool, Downloader};
use crate::java::catalog::JavaCatalogEntry;
use crate::java::resolver::JavaResolver;
use crate::java::JavaVendor;
use crate::modpack::actor::{GameDirActor, SyncDeps};
use crate::modpack::manifest::ManifestFetcher;
use crate::modpack::sha_index::ShaIndexStore;
use crate::modpack::ModpackCore;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{
    FakeDnsResolver, FakeFileSystem, FakeHttpClient, FakeProcessRunner, InMemoryLocalStore,
    InMemorySecretStore,
};
use crate::ports::idgen::DeterministicIdGen;
use crate::ports::secret::SecretStore as _;
use std::net::IpAddr;
use std::path::PathBuf;

use super::tests::*;

pub(super) async fn launch_harness(
    manifest: crate::modpack::manifest::Manifest,
    contents: &[(&str, &[u8])],
    banned: bool,
    seed_cached_manifest_age_ms: Option<i64>,
) -> LaunchHarness {
    let fake = FakeHttpClient::new();
    let hdr = vec![("content-type".to_string(), "application/json".to_string())];
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/manifest",
        200,
        hdr.clone(),
        vec![serde_json::to_vec(&manifest).unwrap()],
    );
    for (path, bytes) in contents {
        fake.add_route(
            "GET",
            &format!("https://cdn.example/{path}"),
            200,
            vec![],
            vec![bytes.to_vec()],
        );
    }
    // Mojang catalog routes.
    fake.add_route(
        "GET",
        "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
        200,
        hdr.clone(),
        vec![br#"{"versions":[{"id":"1.21.1","url":"https://piston-meta.mojang.com/v.json"}]}"#.to_vec()],
    );
    let lib_content = b"library-bytes";
    fake.add_route(
        "GET",
        "https://piston-meta.mojang.com/v.json",
        200,
        hdr.clone(),
        vec![format!(
            r#"{{"id":"1.21.1","mainClass":"net.minecraft.client.main.Main","assetIndex":{{"url":"https://piston-data.mojang.com/assets.json"}},"libraries":[{{"name":"org.example:liba:1.0","downloads":{{"artifact":{{"url":"https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar","sha1":"{}","size":{}}}}}}}]}}"#,
            sha1_hex(lib_content),
            lib_content.len()
        )
        .into_bytes()],
    );
    fake.add_route(
        "GET",
        "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar",
        200,
        vec![],
        vec![lib_content.to_vec()],
    );
    fake.add_route(
        "GET",
        "https://piston-data.mojang.com/assets.json",
        200,
        hdr.clone(),
        vec![br#"{"objects":{}}"#.to_vec()],
    );
    // Профиль Fabric и jar лоадера с sha1 sidecar.
    fake.add_route(
        "GET",
        "https://meta.fabricmc.net/v2/versions/loader/1.21.1/0.16.9/profile/json",
        200,
        vec![],
        vec![br#"{"mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9","url":"https://maven.fabricmc.net/"}]}"#.to_vec()],
    );
    let jar_url = "https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar";
    let jar = b"fabric-loader-jar".as_slice();
    fake.add_route("GET", &format!("{jar_url}.sha1"), 200, vec![], vec![sha1_hex(jar).into_bytes()]);
    fake.add_route("GET", jar_url, 200, vec![], vec![jar.to_vec()]);

    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let key = InstanceKey {
        server_id: "srv1".to_string(),
        build_key: "buildA".to_string(),
        loader: manifest.loader.as_str().to_string(),
    };
    let clock = ManualClock::new(1_000_000_000);
    let clock_dyn: Arc<dyn Clock> = Arc::new(clock.clone());
    let registry = Arc::new(crate::operations::OperationRegistry::new(Arc::new(
        DeterministicIdGen::new(31),
    )));
    let resolver = FakeDnsResolver::new();
    for host in [
        "cdn.example",
        "piston-meta.mojang.com",
        "libraries.minecraft.net",
        "piston-data.mojang.com",
        "maven.fabricmc.net",
        "maven.neoforged.net",
        "meta.fabricmc.net",
        "api.adoptium.net",
    ] {
        resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
    }
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec![
                "127.0.0.1".to_string(),
                "cdn.example".to_string(),
                "piston-meta.mojang.com".to_string(),
                "libraries.minecraft.net".to_string(),
                "piston-data.mojang.com".to_string(),
                "maven.fabricmc.net".to_string(),
                "maven.neoforged.net".to_string(),
                "meta.fabricmc.net".to_string(),
                "api.adoptium.net".to_string(),
            ],
            allow_private_dev: true,
        },
        Arc::new(resolver),
    ));
    let journal_store: Arc<dyn crate::ports::local_store::LocalStore> =
        Arc::new(InMemoryLocalStore::new());
    let sha = Arc::new(ShaIndexStore::new(journal_store.clone()));
    let pool = Arc::new(DownloadPool::new(4));
    let downloader = Arc::new(Downloader::new(
        backend.clone(),
        fs.clone(),
        clock_dyn.clone(),
        Arc::new(DeterministicIdGen::new(32)),
        pool.clone(),
    ));
    let secret = Arc::new(InMemorySecretStore::default());
    let hub = Arc::new(crate::logs::LogHub::new(
        clock_dyn.clone(),
        fs.clone(),
        PathBuf::from("logs/core.log"),
    ));
    let session = SessionActor::spawn_with_store(
        secret.clone(),
        crate::auth::api::AuthApi::new(backend.clone()),
        fs.clone(),
        paths.clone(),
        clock_dyn.clone(),
        registry.clone(),
        Arc::new(InMemoryLocalStore::new()),
        Arc::new(DeterministicIdGen::new(33)),
        Some(hub.clone()),
    );
    let fetcher = Arc::new(ManifestFetcher::new(
        backend.clone(),
        fs.clone(),
        paths.clone(),
        clock_dyn.clone(),
        "http://127.0.0.1:8080".to_string(),
        Arc::new(session.clone()),
        crate::modpack::manifest::ManifestApiMode::New,
    ));
    let settings = crate::settings::SettingsActor::spawn(fs.clone(), paths.settings());
    let modpack_actor = GameDirActor::spawn_with_sync(
        fs.clone(),
        paths.clone(),
        SyncDeps {
            fetcher: fetcher.clone(),
            backend: backend.clone(),
            sha_index: sha.clone(),
            pool: pool.clone(),
            clock: clock_dyn.clone(),
            idgen: Arc::new(DeterministicIdGen::new(34)),
            registry: registry.clone(),
            logs: None,
            settings: Some(settings.clone()),
            journal_store: journal_store.clone(),
        },
    );
    let runner = Arc::new(FakeProcessRunner::new());
    runner.script_output("bin/java", "openjdk 21.0.3 Temurin");
    let java_resolver = Arc::new(JavaResolver::with_catalog_entries(
        fs.clone(),
        downloader.clone(),
        paths.clone(),
        runner.clone(),
        vec![JavaCatalogEntry {
            vendor: JavaVendor::Temurin,
            major: 21,
            download_url: "https://api.adoptium.net/fake21".to_string(),
            sha256: String::new(),
            known_bad_versions: Vec::new(),
        }],
        Vec::new(),
    ));
    let catalog = Arc::new(crate::minecraft::catalog::MinecraftCatalog::new(
        backend.clone(),
        downloader.clone(),
        fs.clone(),
    ));
    let guard = Arc::new(crate::minecraft::process_guard::ProcessGuard::with_paths(
        Arc::new(InMemoryLocalStore::new()),
        fs.clone(),
        runner.clone(),
        clock_dyn.clone(),
        paths.clone(),
    ));
    let launch_actor = LaunchActor::spawn(LaunchDeps {
        sync: Arc::new(GameDirSyncPort { actor: modpack_actor.clone() }),
        java: java_resolver,
        catalog,
        downloader,
        runner: runner.clone(),
        guard,
        settings: settings.clone(),
        registry: registry.clone(),
        clock: clock_dyn.clone(),
        session: session.clone(),
        modpack: Arc::new(ModpackCore { actor: modpack_actor, fetcher: fetcher.clone() }),
        fs: fs.clone(),
        paths: paths.clone(),
        logs: Some(hub.clone()),
        agent: None,
        external: None,
        diagnostics: None,
    });

    // Сид сессии (токен ygg + профиль) напрямую в стор и кэш — без логина.
    {
        secret
            .set(
                "session:current",
                r#"{"profile_id":"u1","generation":1}"#,
            )
            .await
            .unwrap();
        secret.set("session:u1:access:ygg", "YGG-TOKEN").await.unwrap();
        secret.set("session:u1:access:launcher", "YGG-TOKEN").await.unwrap();
        secret.set("session:u1:refresh:device", "REFRESH").await.unwrap();
        let cache = serde_json::json!({
            "profile_id": "u1", "generation": 1,
            "profile": {"profile_id": "u1", "username": "Steve", "banned": banned},
            "access_expires_at_ms": {"ygg": 9999999999999i64, "launcher": 9999999999999i64},
        });
        fs.write_atomic(
            &paths.profile_cache(),
            &serde_json::to_vec(&cache).unwrap(),
            0o600,
        )
        .await
        .unwrap();
        if let Some(age_ms) = seed_cached_manifest_age_ms {
            let cache_entry = crate::modpack::manifest::ManifestCache {
                fetched_at_ms: clock.now_ms() - age_ms,
                etag: None,
                server_id: "srv1".to_string(),
                manifest: manifest.clone(),
            };
            fs.write_atomic(
                &paths.manifest_cache(&key),
                &serde_json::to_vec(&cache_entry).unwrap(),
                0o600,
            )
            .await
            .unwrap();
        }
    }

    // Установленная managed-Java 21 (seed до resolve).
    let java_bin = paths.java_runtime_dir("temurin", 21)
        .join(format!("bin/java{}", std::env::consts::EXE_SUFFIX));
    fs.seed_file(&java_bin, b"java".to_vec());

    LaunchHarness { actor: launch_actor, hub, runner, fake, fs, paths, clock, settings }
}
