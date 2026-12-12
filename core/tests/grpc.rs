//! Интеграционный тест: реальный gRPC-сервер на свободном порту.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use prost::Message as _;
use stardust_core::auth::api::AuthApi;
use stardust_core::auth::session::SessionActor;
use stardust_core::backend::{AllowlistPolicy, BackendClient};
use stardust_core::logs::{LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain};
use stardust_core::modpack::actor::GameDirActor;
use stardust_core::modpack::manifest::{ManifestApiMode, ManifestFetcher};
use stardust_core::modpack::ModpackCore;
use stardust_core::operations::OperationRegistry;
use stardust_core::paths::DataPaths;
use stardust_core::ports::clock::SystemClock;
use stardust_core::ports::fake::{
    FakeDnsResolver, FakeHttpClient, InMemoryLocalStore, InMemorySecretStore,
};
use stardust_core::ports::secret::SecretStore;
use stardust_core::ports::{DegradedFileSecretStore, FileSystem, RealFileSystem, SystemIdGen};
use stardust_core::proto::auth_service_client::AuthServiceClient;
use stardust_core::proto::core_service_client::CoreServiceClient;
use stardust_core::proto::log_service_client::LogServiceClient;
use stardust_core::proto::minecraft_service_client::MinecraftServiceClient;
use stardust_core::proto::modpack_service_client::ModpackServiceClient;
use stardust_core::proto::settings_service_client::SettingsServiceClient;
use stardust_core::proto::{
    CredentialsRequest, Empty, GetInstanceRequest, LogFilter as ProtoLogFilter, LogSource,
    LaunchRequest, LogSubscribeRequest, SecretStoreStrength, SelectProfileRequest,
    SetModEnabledRequest, SettingsPatch, SubscribeOperationRequest, SyncNowRequest,
};
use stardust_core::settings::SettingsActor;
use stardust_core::CoreDeps;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

// Порт больше не «угадывается» bind-отпустить-bind: start_server_with_deps
// биндит tokio TcpListener ДО спавна сервера и передаёт его в
// serve_with_listener — сокет слушает с момента bind, гонки
// connect-vs-listen и `Connection refused` не существует по построению.

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stardust-grpc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn test_auth(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    registry: Arc<OperationRegistry>,
    secret_store: Arc<dyn SecretStore>,
    hub: Arc<LogHub>,
    fake: FakeHttpClient,
) -> SessionActor {
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ));
    SessionActor::spawn_with_store(
        secret_store,
        AuthApi::new(backend),
        fs,
        paths.clone(),
        Arc::new(SystemClock),
        registry,
        Arc::new(InMemoryLocalStore::new()),
        Arc::new(SystemIdGen),
        Some(hub),
    )
}

fn test_modpack(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    auth: &SessionActor,
    fake: FakeHttpClient,
    registry: Arc<OperationRegistry>,
) -> Arc<ModpackCore> {
    use stardust_core::downloader::DownloadPool;
    use stardust_core::modpack::actor::SyncDeps;
    use stardust_core::modpack::sha_index::ShaIndexStore;

    let resolver = FakeDnsResolver::new();
    resolver.add("cdn.example", vec!["93.184.216.34".parse().unwrap()]);
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string(), "cdn.example".to_string()],
            allow_private_dev: true,
        },
        Arc::new(resolver),
    ));
    let token_source: Arc<dyn stardust_core::modpack::manifest::ManifestTokenSource> =
        Arc::new(auth.clone());
    let fetcher = Arc::new(ManifestFetcher::new(
        backend.clone(),
        fs.clone(),
        paths.clone(),
        Arc::new(SystemClock),
        "http://127.0.0.1:8080".to_string(),
        token_source,
        ManifestApiMode::New,
    ));
    let journal_store: Arc<dyn stardust_core::ports::local_store::LocalStore> =
        Arc::new(InMemoryLocalStore::new());
    Arc::new(ModpackCore {
        actor: GameDirActor::spawn_with_sync(
            fs.clone(),
            paths.clone(),
            SyncDeps {
                fetcher: fetcher.clone(),
                backend,
                sha_index: Arc::new(ShaIndexStore::new(journal_store.clone())),
                pool: Arc::new(DownloadPool::new(4)),
                clock: Arc::new(SystemClock),
                idgen: Arc::new(SystemIdGen),
                registry,
                logs: None,
                settings: None,
                journal_store,
            },
        ),
        fetcher,
    })
}

fn test_java(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    fake: FakeHttpClient,
    runner: Arc<stardust_core::ports::fake::FakeProcessRunner>,
) -> Arc<stardust_core::java::resolver::JavaResolver> {
    use stardust_core::downloader::DownloadPool;
    use stardust_core::java::catalog::{JavaCatalogEntry, JavaVendor};
    use stardust_core::java::resolver::JavaResolver;

    let resolver = FakeDnsResolver::new();
    resolver.add("api.adoptium.net", vec!["93.184.216.34".parse().unwrap()]);
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["api.adoptium.net".to_string()],
            allow_private_dev: true,
        },
        Arc::new(resolver),
    ));
    Arc::new(JavaResolver::with_catalog_entries(
        fs.clone(),
        Arc::new(stardust_core::downloader::Downloader::new(
            backend,
            fs,
            Arc::new(SystemClock),
            Arc::new(SystemIdGen),
            Arc::new(DownloadPool::new(4)),
        )),
        paths.clone(),
        runner,
        vec![JavaCatalogEntry {
            vendor: JavaVendor::Temurin,
            major: 21,
            download_url: "https://api.adoptium.net/fake21".to_string(),
            sha256: String::new(),
            known_bad_versions: Vec::new(),
        }],
        Vec::new(),
    ))
}

fn test_launch(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    registry: Arc<OperationRegistry>,
    auth: SessionActor,
    fake: FakeHttpClient,
) -> stardust_core::minecraft::launch::LaunchActor {
    use stardust_core::downloader::DownloadPool;
    
    
    use stardust_core::minecraft::catalog::MinecraftCatalog;
    use stardust_core::minecraft::launch::{GameDirSyncPort, LaunchActor, LaunchDeps};
    use stardust_core::minecraft::process_guard::ProcessGuard;
    use stardust_core::ports::fake::FakeProcessRunner;

    let modpack = test_modpack(fs.clone(), paths, &auth, fake.clone(), registry.clone());
    let extended = |hosts: &[&str]| {
        let resolver = FakeDnsResolver::new();
        for host in hosts {
            resolver.add(host, vec!["93.184.216.34".parse().unwrap()]);
        }
        Arc::new(BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy {
                allowed_hosts: hosts.iter().map(|h| h.to_string()).collect(),
                allow_private_dev: true,
            },
            Arc::new(resolver),
        ))
    };
    let runner = Arc::new(FakeProcessRunner::new());
    let catalog_backend = extended(&[
        "piston-meta.mojang.com",
        "libraries.minecraft.net",
        "resources.download.minecraft.net",
        "piston-data.mojang.com",
        "cdn.example",
    ]);
    let catalog = Arc::new(MinecraftCatalog::new(
        catalog_backend.clone(),
        Arc::new(stardust_core::downloader::Downloader::new(
            catalog_backend,
            fs.clone(),
            Arc::new(SystemClock),
            Arc::new(SystemIdGen),
            Arc::new(DownloadPool::new(4)),
        )),
        fs.clone(),
    ));
    let java = test_java(fs.clone(), paths, fake.clone(), runner.clone());
    LaunchActor::spawn(LaunchDeps {
        sync: Arc::new(GameDirSyncPort { actor: modpack.actor.clone() }),
        java,
        catalog,
        downloader: Arc::new(stardust_core::downloader::Downloader::new(
            extended(&["maven.fabricmc.net", "meta.fabricmc.net", "maven.neoforged.net"]),
            fs.clone(),
            Arc::new(SystemClock),
            Arc::new(SystemIdGen),
            Arc::new(DownloadPool::new(4)),
        )),
        runner: runner.clone(),
        guard: Arc::new(ProcessGuard::with_paths(
            Arc::new(InMemoryLocalStore::new()),
            fs.clone(),
            runner.clone(),
            Arc::new(SystemClock),
            paths.clone(),
        )),
        settings: SettingsActor::spawn(fs.clone(), paths.settings()),
        registry,
        clock: Arc::new(SystemClock),
        session: auth,
        modpack,
        fs,
        paths: paths.clone(),
        logs: None,
        agent: None,
        external: None,
        diagnostics: None,
    })
}

fn test_diagnostics(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    auth: &SessionActor,
    fake: FakeHttpClient,
) -> Arc<stardust_core::diagnostics::CrashCollector> {
    use stardust_core::diagnostics::queue::PendingQueues;
    use stardust_core::diagnostics::telemetry::{TelemetryMode, TelemetryUploader};

    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ));
    let queues = Arc::new(PendingQueues::new(Arc::new(InMemoryLocalStore::new())));
    let telemetry = Arc::new(TelemetryUploader::with_uplink(
        Arc::new(InMemoryLocalStore::new()),
        backend.clone(),
        Arc::new(SystemClock),
        "http://127.0.0.1:8080".to_string(),
        TelemetryMode::New,
    ));
    Arc::new(
        stardust_core::diagnostics::CrashCollector::new(queues, fs, paths.clone(), telemetry)
            .with_clock(Arc::new(SystemClock))
            .with_uplink(
                backend,
                "http://127.0.0.1:8080".to_string(),
                stardust_core::diagnostics::DiagnosticsMode::New,
                Arc::new(auth.clone()),
            ),
    )
}

fn test_update(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    registry: Arc<OperationRegistry>,
) -> stardust_core::update::actor::UpdateActor {
    use stardust_core::downloader::DownloadPool;
    use stardust_core::update::actor::{UpdateActor, UpdateDeps, UpdateMode};

    let backend = Arc::new(BackendClient::new(
        Arc::new(FakeHttpClient::new()),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string(), "cdn.example".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ));
    UpdateActor::spawn(UpdateDeps {
        backend,
        fs: fs.clone(),
        paths: paths.clone(),
        runner: Arc::new(stardust_core::ports::fake::FakeProcessRunner::new()),
        registry,
        clock: Arc::new(SystemClock),
        idgen: Arc::new(SystemIdGen),
        pool: Arc::new(DownloadPool::new(4)),
        store: Arc::new(InMemoryLocalStore::new()),
        settings: SettingsActor::spawn(fs, paths.settings()),
        binary_path: paths.updates_dir().join("stardust-core"),
        current_version: "1.0.0".to_string(),
        base_url: "http://127.0.0.1:8080".to_string(),
        mode: UpdateMode::New,
        logs: None,
    })
}


fn test_backend_for_map() -> Arc<BackendClient> {
    Arc::new(BackendClient::new(
        Arc::new(FakeHttpClient::new()),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string()],
            allow_private_dev: true,
        },
        Arc::new(FakeDnsResolver::new()),
    ))
}

fn test_deps(dir: &PathBuf) -> CoreDeps {
    let paths = DataPaths::new(dir.clone());
    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
    let secret_store: Arc<dyn SecretStore> = Arc::new(DegradedFileSecretStore::new(
        fs.clone(),
        paths.session_dir().join("secrets.json"),
    ));
    let hub = Arc::new(LogHub::new(
        Arc::new(SystemClock),
        fs.clone(),
        paths.core_log(),
    ));
    let auth = test_auth(
        fs.clone(),
        &paths,
        registry.clone(),
        secret_store.clone(),
        hub.clone(),
        FakeHttpClient::new(),
    );
    let modpack = test_modpack(fs.clone(), &paths, &auth, FakeHttpClient::new(), registry.clone());
    let settings_actor = SettingsActor::spawn(fs.clone(), paths.settings());
    CoreDeps {
        settings: settings_actor.clone(),
        map: stardust_core::map::MapProxy::new(test_backend_for_map(), settings_actor.clone()),
        backend: test_backend_for_map(),
        server_url: "http://127.0.0.1:8080".to_string(),
        auth_url: "http://127.0.0.1:8080".to_string(),
        server_api_legacy: true,
        demo_mode: false,
        registry: registry.clone(),
        secret_store,
        logs: hub,
        auth: auth.clone(),
        modpack,
        launch: test_launch(fs.clone(), &paths, registry.clone(), auth.clone(), FakeHttpClient::new()),
        java: test_java(fs.clone(), &paths, FakeHttpClient::new(), Arc::new(stardust_core::ports::fake::FakeProcessRunner::new())),
        diagnostics: test_diagnostics(fs.clone(), &paths, &auth, FakeHttpClient::new()),
        paths: paths.clone(),
        update: test_update(fs.clone(), &paths, registry.clone()),
    }
}

async fn start_server_with_deps(
    deps: CoreDeps,
) -> (SocketAddr, oneshot::Sender<()>, JoinHandle<()>) {
    // Bind ДО спавна: с этого момента ядро (kernel) слушает порт и ставит
    // соединения в backlog — клиентский connect не может получить refused.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind тест-листенера до спавна сервера");
    let addr = listener.local_addr().expect("адрес порта");
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        stardust_core::serve_with_listener(listener, deps, async {
            let _ = shutdown_rx.await;
        })
        .await
        .expect("сервер стартует");
    });
    (addr, shutdown_tx, server)
}

async fn start_test_server(
    name: &str,
) -> (SocketAddr, PathBuf, oneshot::Sender<()>, JoinHandle<()>) {
    let dir = temp_dir(name);
    let deps = test_deps(&dir);
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    (addr, dir, shutdown_tx, server)
}

async fn stop_server(shutdown_tx: oneshot::Sender<()>, server: JoinHandle<()>) {
    let _ = shutdown_tx.send(());
    let _ = tokio::time::timeout(Duration::from_secs(5), server).await;
}

async fn connect_core(url: &str) -> CoreServiceClient<tonic::transport::Channel> {
    let mut core = None;
    for _ in 0..50 {
        match CoreServiceClient::connect(url.to_string()).await {
            Ok(client) => {
                core = Some(client);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
    core.expect("gRPC-сервер не поднялся за 5 секунд")
}

#[tokio::test(flavor = "multi_thread")]
async fn version_and_settings_over_grpc() {
    let (addr, dir, shutdown_tx, server) = start_test_server("main").await;
    let url = format!("http://{addr}");
    let mut core = connect_core(&url).await;

    let info = core
        .get_version(Empty {})
        .await
        .expect("get_version")
        .into_inner();
    assert!(!info.core.is_empty());
    assert!(!info.protocol.is_empty());

    let health = core.health(Empty {}).await.expect("health").into_inner();
    assert!(health.serving);

    let mut settings = SettingsServiceClient::connect(url)
        .await
        .expect("settings client");

    let before = settings
        .get_settings(Empty {})
        .await
        .expect("get_settings")
        .into_inner();
    assert!(!before.legacy_design);

    let after = settings
        .update_settings(SettingsPatch {
            legacy_design: Some(true),
            ..Default::default()
        })
        .await
        .expect("update_settings")
        .into_inner();
    assert!(after.legacy_design);

    let again = settings
        .get_settings(Empty {})
        .await
        .expect("get_settings again")
        .into_inner();
    assert!(again.legacy_design);

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

fn core_log_input(message: &str) -> LogRecordInput {
    LogRecordInput {
        level: LogLevelDomain::Info,
        source: LogSourceDomain::Core,
        target: "test".to_string(),
        message: message.to_string(),
        operation_id: None,
        instance_key: None,
        session_id: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn subscribe_replays_from_cursor() {
    let dir = temp_dir("logreplay");
    let paths = DataPaths::new(dir.clone());
    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let hub = Arc::new(LogHub::new(
        Arc::new(SystemClock),
        fs.clone(),
        paths.core_log(),
    ));
    hub.record(core_log_input("replay-one"));
    hub.record(core_log_input("replay-two"));
    hub.record(core_log_input("replay-three"));

    let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
    let secret_store: Arc<dyn SecretStore> = Arc::new(DegradedFileSecretStore::new(
        fs.clone(),
        paths.session_dir().join("secrets.json"),
    ));
    let auth = test_auth(
        fs.clone(),
        &paths,
        registry.clone(),
        secret_store.clone(),
        hub.clone(),
        FakeHttpClient::new(),
    );
    let settings_actor = SettingsActor::spawn(fs.clone(), paths.settings());
    let deps = CoreDeps {
        settings: settings_actor.clone(),
        map: stardust_core::map::MapProxy::new(test_backend_for_map(), settings_actor.clone()),
        backend: test_backend_for_map(),
        server_url: "http://127.0.0.1:8080".to_string(),
        auth_url: "http://127.0.0.1:8080".to_string(),
        server_api_legacy: true,
        demo_mode: false,
        registry: registry.clone(),
        secret_store: secret_store.clone(),
        auth: auth.clone(),
        launch: test_launch(fs.clone(), &paths, registry.clone(), auth.clone(), FakeHttpClient::new()),
        java: test_java(fs.clone(), &paths, FakeHttpClient::new(), Arc::new(stardust_core::ports::fake::FakeProcessRunner::new())),
        diagnostics: test_diagnostics(fs.clone(), &paths, &auth, FakeHttpClient::new()),
        paths: paths.clone(),
        update: test_update(fs.clone(), &paths, registry.clone()),
        modpack: test_modpack(fs.clone(), &paths, &auth, FakeHttpClient::new(), registry.clone()),
        logs: hub.clone(),
    };
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");
    let mut logs_client = LogServiceClient::connect(url.clone())
        .await
        .expect("logs client");

    // Невалидный regex — типизированная ошибка до стрима, не пустой результат.
    let invalid = logs_client
        .subscribe_logs(LogSubscribeRequest {
            filter: Some(ProtoLogFilter {
                query: Some("[".to_string()),
                regex: true,
                ..Default::default()
            }),
            cursor_seq: 0,
        })
        .await;
    let status = invalid.unwrap_err();
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
    let info = stardust_core::proto::ErrorInfo::decode(status.details()).unwrap();
    assert_eq!(info.code, "logs.invalid_filter");

    let response = logs_client
        .subscribe_logs(LogSubscribeRequest {
            filter: Some(ProtoLogFilter {
                source: Some(LogSource::Core as i32),
                ..Default::default()
            }),
            cursor_seq: 1,
        })
        .await
        .expect("subscribe_logs");
    let mut stream = response.into_inner();
    let first = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("первая запись не пришла вовремя")
        .expect("стрим закрылся")
        .expect("ошибка стрима");
    assert_eq!(first.seq, 2);
    assert_eq!(first.message, "replay-two");
    let second = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("вторая запись не пришла вовремя")
        .expect("стрим закрылся")
        .expect("ошибка стрима");
    assert_eq!(second.seq, 3);
    assert_eq!(second.message, "replay-three");

    drop(stream);
    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn readonly_data_dir_fallback_is_visible_in_logs() {
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("readonly");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    let paths = DataPaths::new(dir.clone());
    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let hub = Arc::new(LogHub::new(
        Arc::new(SystemClock),
        fs.clone(),
        paths.core_log(),
    ));
    hub.record(core_log_input("starting on a read-only data dir"));

    let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
    let secret_store: Arc<dyn SecretStore> = Arc::new(DegradedFileSecretStore::new(
        fs.clone(),
        paths.session_dir().join("secrets.json"),
    ));
    let auth = test_auth(
        fs.clone(),
        &paths,
        registry.clone(),
        secret_store.clone(),
        hub.clone(),
        FakeHttpClient::new(),
    );
    let settings_actor = SettingsActor::spawn(fs.clone(), paths.settings());
    let deps = CoreDeps {
        settings: settings_actor.clone(),
        map: stardust_core::map::MapProxy::new(test_backend_for_map(), settings_actor.clone()),
        backend: test_backend_for_map(),
        server_url: "http://127.0.0.1:8080".to_string(),
        auth_url: "http://127.0.0.1:8080".to_string(),
        server_api_legacy: true,
        demo_mode: false,
        registry: registry.clone(),
        secret_store: secret_store.clone(),
        auth: auth.clone(),
        launch: test_launch(fs.clone(), &paths, registry.clone(), auth.clone(), FakeHttpClient::new()),
        java: test_java(fs.clone(), &paths, FakeHttpClient::new(), Arc::new(stardust_core::ports::fake::FakeProcessRunner::new())),
        diagnostics: test_diagnostics(fs.clone(), &paths, &auth, FakeHttpClient::new()),
        paths: paths.clone(),
        update: test_update(fs.clone(), &paths, registry.clone()),
        modpack: test_modpack(fs.clone(), &paths, &auth, FakeHttpClient::new(), registry.clone()),
        logs: hub.clone(),
    };
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");

    let mut core = connect_core(&url).await;
    let health = core.health(Empty {}).await.expect("health").into_inner();
    assert!(health.serving, "демон обязан стартовать на read-only data_dir");

    let mut logs_client = LogServiceClient::connect(url)
        .await
        .expect("logs client");
    let response = logs_client
        .subscribe_logs(LogSubscribeRequest {
            filter: Some(ProtoLogFilter {
                source: Some(LogSource::Core as i32),
                ..Default::default()
            }),
            cursor_seq: 0,
        })
        .await
        .expect("subscribe_logs");
    let mut stream = response.into_inner();
    let mut found_fallback = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline - tokio::time::Instant::now();
        match tokio::time::timeout(remaining, stream.next()).await {
            Ok(Some(Ok(entry))) => {
                if entry.message.contains("log fallback") {
                    found_fallback = true;
                    break;
                }
            }
            Ok(Some(Err(err))) => panic!("ошибка стрима логов: {err}"),
            Ok(None) => break,
            Err(_) => break,
        }
    }
    assert!(
        found_fallback,
        "fallback-диагностика не видна через SubscribeLogs (тихий дефолт запрещён)"
    );

    drop(stream);
    stop_server(shutdown_tx, server).await;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn health_reports_degraded_secret_store() {
    let (addr, dir, shutdown_tx, server) = start_test_server("health").await;
    let url = format!("http://{addr}");
    let mut core = connect_core(&url).await;

    let health = core.health(Empty {}).await.expect("health").into_inner();
    assert!(health.serving);
    assert_eq!(
        health.secret_store_strength,
        SecretStoreStrength::DegradedFile as i32
    );
    assert_eq!(health.degraded_reason, "degraded_file_secret_store");
    assert!(health.busy_operations.is_empty());

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[tokio::test(flavor = "multi_thread")]
async fn auth_login_operation_over_grpc() {
    let dir = temp_dir("authlogin");
    let paths = DataPaths::new(dir.clone());
    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![br#"{"challenge_id":"","purpose":"login","status":"authenticated","expires_at_ms":0,"tokens":{"access":{"launcher":"ACCESS-E2E-SECRET"},"refresh_token":"REFRESH-E2E-SECRET","access_expires_at_ms":{"launcher":9999999999},"profile":{"profile_id":"u1","username":"Steve","banned":false}}}"#.to_vec()],
    );
    let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
    let secret_store: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::default());
    let hub = Arc::new(LogHub::new(
        Arc::new(SystemClock),
        fs.clone(),
        paths.core_log(),
    ));
    let auth = test_auth(
        fs.clone(),
        &paths,
        registry.clone(),
        secret_store.clone(),
        hub.clone(),
        fake.clone(),
    );
    let settings_actor = SettingsActor::spawn(fs.clone(), paths.settings());
    let deps = CoreDeps {
        settings: settings_actor.clone(),
        map: stardust_core::map::MapProxy::new(test_backend_for_map(), settings_actor.clone()),
        backend: test_backend_for_map(),
        server_url: "http://127.0.0.1:8080".to_string(),
        auth_url: "http://127.0.0.1:8080".to_string(),
        server_api_legacy: true,
        demo_mode: false,
        registry: registry.clone(),
        secret_store: secret_store.clone(),
        auth: auth.clone(),
        launch: test_launch(fs.clone(), &paths, registry.clone(), auth.clone(), fake.clone()),
        java: test_java(fs.clone(), &paths, fake.clone(), Arc::new(stardust_core::ports::fake::FakeProcessRunner::new())),
        diagnostics: test_diagnostics(fs.clone(), &paths, &auth, fake.clone()),
        paths: paths.clone(),
        update: test_update(fs.clone(), &paths, registry.clone()),
        modpack: test_modpack(fs.clone(), &paths, &auth, FakeHttpClient::new(), registry.clone()),
        logs: hub,
    };
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");
    let mut auth_client = AuthServiceClient::connect(url.clone())
        .await
        .expect("auth client");

    let login_response = auth_client
        .login(CredentialsRequest {
            username: "Steve".to_string(),
            password: "password123".to_string(),
        })
        .await
        .expect("login")
        .into_inner();
    let op_id = login_response.operation_id.clone();
    assert!(!op_id.is_empty());

    let response = auth_client
        .subscribe_operation(SubscribeOperationRequest {
            operation_id: op_id.clone(),
            from_seq: 0,
        })
        .await
        .expect("subscribe_operation");
    let mut stream = response.into_inner();
    let mut snapshots_text = Vec::new();
    let mut reached_authenticated = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline - tokio::time::Instant::now();
        match tokio::time::timeout(remaining, stream.next()).await {
            Ok(Some(Ok(snap))) => {
                snapshots_text.extend_from_slice(&snap.encode_to_vec());
                if snap.phase == "auth.authenticated" && snap.state == "succeeded" {
                    reached_authenticated = true;
                    break;
                }
            }
            Ok(Some(Err(err))) => panic!("ошибка стрима операций: {err}"),
            Ok(None) => break,
            Err(_) => break,
        }
    }
    assert!(reached_authenticated, "операция не дошла до auth.authenticated");

    let session = auth_client
        .get_session(Empty {})
        .await
        .expect("get_session")
        .into_inner();
    assert!(session.authenticated);
    let session_bytes = session.encode_to_vec();
    let profile = session.profile.expect("профиль в SessionState");
    assert_eq!(profile.username, "Steve");
    assert!(!profile.banned);

    // Токены отсутствуют в сериализованных ответах (поиск по bytes).
    let mut all_bytes = login_response.encode_to_vec();
    all_bytes.extend_from_slice(&session_bytes);
    all_bytes.extend_from_slice(&snapshots_text);
    assert!(!contains_bytes(&all_bytes, b"ACCESS-E2E-SECRET"), "access-токен утёк в proto");
    assert!(!contains_bytes(&all_bytes, b"REFRESH-E2E-SECRET"), "refresh-токен утёк в proto");

    drop(stream);
    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn modpack_manifest_and_choices_over_grpc() {
    let dir = temp_dir("modpack");
    let paths = DataPaths::new(dir.clone());
    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![br#"{"challenge_id":"","purpose":"login","status":"authenticated","expires_at_ms":0,"tokens":{"access":{"launcher":"ACCESS-MODPACK"},"refresh_token":"REFRESH-MODPACK","access_expires_at_ms":{"launcher":9999999999999},"profile":{"profile_id":"u1","username":"Steve","banned":false}}}"#.to_vec()],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/manifest",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![br#"{"server_id":"srv1","channel":"stable","build_key":"buildA","build_name":"Pack","mc_version":"1.21.1","loader":"fabric","files":[{"mod_id":"commonmod","path":"mods/common.jar","size":10,"blake3":"h0","side":"both","optional":true,"enabled_by_default":true,"overwrite":true},{"mod_id":"perfmod","path":"mods/perf.jar","size":10,"blake3":"h1","side":"both","optional":true,"enabled_by_default":true,"overwrite":true,"profiles":["perf"]}],"profiles":[{"profile_id":"perf","required_tags":[]}],"cdn_hosts":["cdn.example"],"external_mod_policy":"audit_only"}"#.to_vec()],
    );
    let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
    let secret_store: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::default());
    let hub = Arc::new(LogHub::new(
        Arc::new(SystemClock),
        fs.clone(),
        paths.core_log(),
    ));
    let auth = test_auth(
        fs.clone(),
        &paths,
        registry.clone(),
        secret_store.clone(),
        hub.clone(),
        fake.clone(),
    );
    let settings_actor = SettingsActor::spawn(fs.clone(), paths.settings());
    let deps = CoreDeps {
        settings: settings_actor.clone(),
        map: stardust_core::map::MapProxy::new(test_backend_for_map(), settings_actor.clone()),
        backend: test_backend_for_map(),
        server_url: "http://127.0.0.1:8080".to_string(),
        auth_url: "http://127.0.0.1:8080".to_string(),
        server_api_legacy: true,
        demo_mode: false,
        registry: registry.clone(),
        secret_store: secret_store.clone(),
        auth: auth.clone(),
        launch: test_launch(fs.clone(), &paths, registry.clone(), auth.clone(), fake.clone()),
        java: test_java(fs.clone(), &paths, fake.clone(), Arc::new(stardust_core::ports::fake::FakeProcessRunner::new())),
        diagnostics: test_diagnostics(fs.clone(), &paths, &auth, fake.clone()),
        paths: paths.clone(),
        update: test_update(fs.clone(), &paths, registry.clone()),
        modpack: test_modpack(fs.clone(), &paths, &auth, fake, registry.clone()),
        logs: hub,
    };
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");

    let mut auth_client = AuthServiceClient::connect(url.clone())
        .await
        .expect("auth client");
    let _ = auth_client
        .login(CredentialsRequest {
            username: "Steve".to_string(),
            password: "password123".to_string(),
        })
        .await
        .expect("login для launcher-токена")
        .into_inner();
    // Даём login-операции завершиться и сохранить токен. В окне записи
    // пары «токен+профиль-кэш» access_token честно может вернуть
    // транзиентный Err(desync) — это «ещё не готов», а не провал теста.
    for _ in 0..100 {
        match auth.access_token("launcher").await {
            Ok(Some(_)) => break,
            _ => tokio::time::sleep(Duration::from_millis(10)).await,
        }
    }
    assert!(auth.access_token("launcher").await.unwrap().is_some());

    let mut modpack = ModpackServiceClient::connect(url.clone())
        .await
        .expect("modpack client");
    let instance = || GetInstanceRequest {
        server_id: "srv1".to_string(),
        build_key: "buildA".to_string(),
        loader: "fabric".to_string(),
        channel: "stable".to_string(),
    };
    let state = modpack
        .get_manifest_state(instance())
        .await
        .expect("get_manifest_state")
        .into_inner();
    assert_eq!(state.server_id, "srv1");
    assert_eq!(state.loader, "fabric");
    assert_eq!(state.mc_version, "1.21.1");
    assert!(!state.offline);

    let choices = modpack
        .get_mod_choices(instance())
        .await
        .expect("get_mod_choices")
        .into_inner();
    assert_eq!(choices.choices.len(), 2);
    assert!(choices.choices.iter().all(|c| c.enabled));
    assert!(choices.choices.iter().all(|c| !c.present));

    let toggled = modpack
        .set_mod_enabled(SetModEnabledRequest {
            server_id: "srv1".to_string(),
            build_key: "buildA".to_string(),
            loader: "fabric".to_string(),
            mod_id: "commonmod".to_string(),
            enabled: false,
        })
        .await
        .expect("set_mod_enabled")
        .into_inner();
    assert_eq!(toggled.generation, 1);
    assert!(!toggled.queued);

    modpack
        .select_profile(SelectProfileRequest {
            server_id: "srv1".to_string(),
            build_key: "buildA".to_string(),
            loader: "fabric".to_string(),
            profile_id: "perf".to_string(),
        })
        .await
        .expect("select_profile")
        .into_inner();
    let filtered = modpack
        .get_mod_choices(instance())
        .await
        .expect("get_mod_choices после профиля")
        .into_inner();
    let ids: Vec<&str> = filtered.choices.iter().map(|c| c.mod_id.as_str()).collect();
    assert_eq!(ids, vec!["commonmod", "perfmod"]);
    let common = filtered
        .choices
        .iter()
        .find(|c| c.mod_id == "commonmod")
        .unwrap();
    assert!(!common.enabled, "toggle переживает профиль-фильтр");

    // PrepareLaunch поверх того же манифеста: без загрузок, с полями.
    let mut minecraft = MinecraftServiceClient::connect(url.clone())
        .await
        .expect("minecraft client");
    let prepare = minecraft
        .prepare_launch(LaunchRequest {
            server_id: "srv1".to_string(),
            build_key: "buildA".to_string(),
            loader: "fabric".to_string(),
            channel: "stable".to_string(),
        })
        .await
        .expect("prepare_launch")
        .into_inner();
    assert_eq!(prepare.mc_version, "1.21.1");
    assert_eq!(prepare.loader, "fabric");
    assert!(prepare.conflicts.is_empty());
    assert!(!prepare.offline_stale);

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_now_over_grpc_with_fakes() {
    let dir = temp_dir("syncnow");
    let paths = DataPaths::new(dir.clone());
    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let hash = |bytes: &[u8]| blake3::hash(bytes).to_hex().to_string();
    let manifest_json = |hash: &dyn Fn(&[u8]) -> String| {
        format!(
            r#"{{"server_id":"srv1","channel":"stable","build_key":"buildA","build_name":"Pack","mc_version":"1.21.1","loader":"fabric","files":[{{"mod_id":"moda","path":"mods/a.jar","size":9,"blake3":"{}","side":"both","optional":false,"enabled_by_default":true,"overwrite":true}},{{"mod_id":"modb","path":"mods/b.jar","size":9,"blake3":"{}","side":"both","optional":false,"enabled_by_default":true,"overwrite":true}}],"profiles":[],"cdn_hosts":["cdn.example"],"external_mod_policy":"audit_only"}}"#,
            hash(b"content-a"),
            hash(b"content-b")
        )
    };
    let fake = FakeHttpClient::new();
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![br#"{"challenge_id":"","purpose":"login","status":"authenticated","expires_at_ms":0,"tokens":{"access":{"launcher":"ACCESS-SYNC"},"refresh_token":"REFRESH-SYNC","access_expires_at_ms":{"launcher":9999999999999},"profile":{"profile_id":"u1","username":"Steve","banned":false}}}"#.to_vec()],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/manifest",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![manifest_json(&hash).into_bytes()],
    );
    fake.add_route(
        "GET",
        "https://cdn.example/mods/a.jar",
        200,
        vec![],
        vec![b"content-a".to_vec()],
    );
    fake.add_route(
        "GET",
        "https://cdn.example/mods/b.jar",
        200,
        vec![],
        vec![b"content-b".to_vec()],
    );
    let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
    let secret_store: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::default());
    let hub = Arc::new(LogHub::new(
        Arc::new(SystemClock),
        fs.clone(),
        paths.core_log(),
    ));
    let auth = test_auth(
        fs.clone(),
        &paths,
        registry.clone(),
        secret_store.clone(),
        hub.clone(),
        fake.clone(),
    );
    let settings_actor = SettingsActor::spawn(fs.clone(), paths.settings());
    let deps = CoreDeps {
        settings: settings_actor.clone(),
        map: stardust_core::map::MapProxy::new(test_backend_for_map(), settings_actor.clone()),
        backend: test_backend_for_map(),
        server_url: "http://127.0.0.1:8080".to_string(),
        auth_url: "http://127.0.0.1:8080".to_string(),
        server_api_legacy: true,
        demo_mode: false,
        registry: registry.clone(),
        secret_store: secret_store.clone(),
        auth: auth.clone(),
        launch: test_launch(fs.clone(), &paths, registry.clone(), auth.clone(), FakeHttpClient::new()),
        java: test_java(fs.clone(), &paths, FakeHttpClient::new(), Arc::new(stardust_core::ports::fake::FakeProcessRunner::new())),
        diagnostics: test_diagnostics(fs.clone(), &paths, &auth, FakeHttpClient::new()),
        paths: paths.clone(),
        update: test_update(fs.clone(), &paths, registry.clone()),
        modpack: test_modpack(fs.clone(), &paths, &auth, fake.clone(), registry.clone()),
        logs: hub,
    };
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");

    let mut auth_client = AuthServiceClient::connect(url.clone())
        .await
        .expect("auth client");
    let _ = auth_client
        .login(CredentialsRequest {
            username: "Steve".to_string(),
            password: "password123".to_string(),
        })
        .await
        .expect("login для launcher-токена")
        .into_inner();
    for _ in 0..100 {
        match auth.access_token("launcher").await {
            Ok(Some(_)) => break,
            _ => tokio::time::sleep(Duration::from_millis(10)).await,
        }
    }
    assert!(auth.access_token("launcher").await.unwrap().is_some());

    let mut modpack = ModpackServiceClient::connect(url.clone())
        .await
        .expect("modpack client");
    let sync_req = || SyncNowRequest {
        server_id: "srv1".to_string(),
        build_key: "buildA".to_string(),
        loader: "fabric".to_string(),
        channel: "stable".to_string(),
    };
    async fn run_sync_once(
        modpack: &mut ModpackServiceClient<tonic::transport::Channel>,
        req: SyncNowRequest,
    ) {
        let started = modpack.sync_now(req).await.expect("sync_now").into_inner();
        let response = modpack
            .subscribe_operation(SubscribeOperationRequest {
                operation_id: started.operation_id.clone(),
                from_seq: 0,
            })
            .await
            .expect("subscribe_operation")
            .into_inner();
        let mut stream = response;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline
                .checked_duration_since(tokio::time::Instant::now())
                .expect("sync не завершился вовремя");
            match tokio::time::timeout(remaining, stream.next()).await {
                Ok(Some(Ok(snap))) => {
                    if snap.phase == "sync.done" && snap.state == "succeeded" {
                        return;
                    }
                    if snap.state == "failed" {
                        panic!("sync завершился failed: {snap:?}");
                    }
                }
                Ok(Some(Err(err))) => panic!("ошибка стрима синка: {err}"),
                Ok(None) => panic!("стрим синка закрылся до sync.done"),
                Err(_) => panic!("sync не завершился вовремя"),
            }
        }
    }
    run_sync_once(&mut modpack, sync_req()).await;

    let base = paths.instance_dir(&stardust_core::paths::InstanceKey {
        server_id: "srv1".to_string(),
        build_key: "buildA".to_string(),
        loader: "fabric".to_string(),
    });
    assert_eq!(std::fs::read(base.join("mods/a.jar")).unwrap(), b"content-a");
    assert_eq!(std::fs::read(base.join("mods/b.jar")).unwrap(), b"content-b");
    let file_gets = |fake: &FakeHttpClient| {
        fake.requests()
            .iter()
            .filter(|r| r.url.contains("cdn.example"))
            .count()
    };
    assert_eq!(file_gets(&fake), 2);

    run_sync_once(&mut modpack, sync_req()).await;
    assert_eq!(file_gets(&fake), 2, "второй SyncNow не должен качать неизменённое");

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn crash_flow_over_grpc_with_fakes() {
    use sha1::{Digest as _, Sha1};
    use stardust_core::diagnostics::queue::PendingQueues;
    use stardust_core::diagnostics::telemetry::{TelemetryMode, TelemetryUploader};
    use stardust_core::diagnostics::{CrashCollector, DiagnosticsMode};
    use stardust_core::downloader::DownloadPool;
    use stardust_core::minecraft::catalog::MinecraftCatalog;
    use stardust_core::minecraft::launch::{GameDirSyncPort, LaunchActor, LaunchDeps};
    use stardust_core::minecraft::process_guard::ProcessGuard;
    use stardust_core::ports::fake::FakeProcessRunner;
    use stardust_core::proto::diagnostics_service_client::DiagnosticsServiceClient;
    use stardust_core::proto::minecraft_service_client::MinecraftServiceClient;

    let dir = temp_dir("crashflow");
    let paths = DataPaths::new(dir.clone());
    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let sha1_hex = |bytes: &[u8]| Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let fake = FakeHttpClient::new();
    let hdr = vec![("content-type".to_string(), "application/json".to_string())];
    fake.add_route(
        "POST",
        "http://127.0.0.1:8080/auth/login",
        200,
        hdr.clone(),
        vec![br#"{"challenge_id":"","purpose":"login","status":"authenticated","expires_at_ms":0,"tokens":{"access":{"launcher":"ACCESS-CRASH","ygg":"ACCESS-CRASH"},"refresh_token":"REFRESH-CRASH","access_expires_at_ms":{"launcher":9999999999999,"ygg":9999999999999},"profile":{"profile_id":"u1","username":"Steve","banned":false}}}"#.to_vec()],
    );
    let manifest_json = format!(
        r#"{{"server_id":"srv1","channel":"stable","build_key":"buildA","build_name":"Pack","mc_version":"1.21.1","loader":"fabric","files":[{{"mod_id":"moda","path":"mods/a.jar","size":9,"url":"https://cdn.example/mods/a.jar","blake3":"{}","side":"both","optional":false,"enabled_by_default":true,"overwrite":true}}],"profiles":[],"cdn_hosts":["cdn.example"],"external_mod_policy":"audit_only"}}"#,
        blake3::hash(b"content-a").to_hex()
    );
    fake.add_route("GET", "http://127.0.0.1:8080/manifest", 200, hdr.clone(), vec![manifest_json.into_bytes()]);
    fake.add_route("GET", "https://cdn.example/mods/a.jar", 200, vec![], vec![b"content-a".to_vec()]);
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
    fake.add_route("POST", "http://127.0.0.1:8080/crashes", 200, vec![], vec![b"ok".to_vec()]);

    let backend_for = |hosts: &[&str]| {
        let resolver = FakeDnsResolver::new();
        for host in hosts {
            resolver.add(host, vec!["93.184.216.34".parse().unwrap()]);
        }
        Arc::new(BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy {
                allowed_hosts: hosts.iter().map(|h| h.to_string()).collect(),
                allow_private_dev: true,
            },
            Arc::new(resolver),
        ))
    };
    let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
    let secret_store: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::default());
    let hub = Arc::new(LogHub::new(Arc::new(SystemClock), fs.clone(), paths.core_log()));
    let auth = test_auth(fs.clone(), &paths, registry.clone(), secret_store.clone(), hub.clone(), fake.clone());
    let modpack = test_modpack(fs.clone(), &paths, &auth, fake.clone(), registry.clone());
    let runner = Arc::new(FakeProcessRunner::new());
    runner.script_output("bin/java", "openjdk 21.0.3 Temurin");
    let java_bin = paths.java_runtime_dir("temurin", 21)
        .join(format!("bin/java{}", std::env::consts::EXE_SUFFIX));
    std::fs::create_dir_all(java_bin.parent().unwrap()).unwrap();
    std::fs::write(&java_bin, b"java").unwrap();
    let java = test_java(fs.clone(), &paths, fake.clone(), runner.clone());
    let catalog_backend = backend_for(&["piston-meta.mojang.com", "piston-data.mojang.com", "libraries.minecraft.net"]);
    let catalog = Arc::new(MinecraftCatalog::new(
        catalog_backend.clone(),
        Arc::new(stardust_core::downloader::Downloader::new(
            catalog_backend, fs.clone(), Arc::new(SystemClock), Arc::new(SystemIdGen),
            Arc::new(DownloadPool::new(4)),
        )),
        fs.clone(),
    ));
    let queues = Arc::new(PendingQueues::new(Arc::new(InMemoryLocalStore::new())));
    let telemetry = Arc::new(TelemetryUploader::with_uplink(
        Arc::new(InMemoryLocalStore::new()),
        backend_for(&["127.0.0.1"]),
        Arc::new(SystemClock),
        "http://127.0.0.1:8080".to_string(),
        TelemetryMode::New,
    ));
    let collector = Arc::new(
        CrashCollector::new(queues.clone(), fs.clone(), paths.clone(), telemetry)
            .with_clock(Arc::new(SystemClock))
            .with_uplink(
                backend_for(&["127.0.0.1"]),
                "http://127.0.0.1:8080".to_string(),
                DiagnosticsMode::New,
                Arc::new(auth.clone()),
            ),
    );
    let launch = LaunchActor::spawn(LaunchDeps {
        sync: Arc::new(GameDirSyncPort { actor: modpack.actor.clone() }),
        java: java.clone(),
        catalog,
        downloader: Arc::new(stardust_core::downloader::Downloader::new(
            backend_for(&["maven.fabricmc.net", "meta.fabricmc.net", "maven.neoforged.net"]),
            fs.clone(), Arc::new(SystemClock), Arc::new(SystemIdGen),
            Arc::new(DownloadPool::new(4)),
        )),
        runner: runner.clone(),
        guard: Arc::new(ProcessGuard::with_paths(
            Arc::new(InMemoryLocalStore::new()), fs.clone(), runner.clone(),
            Arc::new(SystemClock), paths.clone(),
        )),
        settings: SettingsActor::spawn(fs.clone(), paths.settings()),
        registry: registry.clone(),
        clock: Arc::new(SystemClock),
        session: auth.clone(),
        modpack: modpack.clone(),
        fs: fs.clone(),
        paths: paths.clone(),
        logs: None,
        agent: None,
        external: None,
        diagnostics: Some(collector.clone()),
    });
    let settings_actor = SettingsActor::spawn(fs.clone(), paths.settings());
    let deps = CoreDeps {
        settings: settings_actor.clone(),
        map: stardust_core::map::MapProxy::new(test_backend_for_map(), settings_actor.clone()),
        backend: test_backend_for_map(),
        server_url: "http://127.0.0.1:8080".to_string(),
        auth_url: "http://127.0.0.1:8080".to_string(),
        server_api_legacy: true,
        demo_mode: false,
        registry: registry.clone(),
        secret_store: secret_store.clone(),
        auth: auth.clone(),
        launch,
        java,
        modpack,
        diagnostics: collector.clone(),
        paths: paths.clone(),
        update: test_update(fs.clone(), &paths, registry.clone()),
        logs: hub,
    };
    // Fatal-лог игры на диске инстанса.
    let key = stardust_core::paths::InstanceKey {
        server_id: "srv1".to_string(),
        build_key: "buildA".to_string(),
        loader: "fabric".to_string(),
    };
    let instance_dir = paths.instance_dir(&key);
    std::fs::create_dir_all(instance_dir.join("logs")).unwrap();
    std::fs::write(
        instance_dir.join("logs/latest.log"),
        "[main/INFO]: Stopping!\n[Render thread/FATAL]: SIGSEGV (0xb) at pc=0x1234\n",
    )
    .unwrap();

    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");
    let mut auth_client = AuthServiceClient::connect(url.clone()).await.expect("auth client");
    let _ = auth_client
        .login(CredentialsRequest {
            username: "Steve".to_string(),
            password: "password123".to_string(),
        })
        .await
        .expect("login")
        .into_inner();
    for _ in 0..100 {
        match auth.access_token("launcher").await {
            Ok(Some(_)) => break,
            _ => tokio::time::sleep(Duration::from_millis(10)).await,
        }
    }

    let mut minecraft = MinecraftServiceClient::connect(url.clone()).await.expect("minecraft client");
    let started = minecraft
        .launch(LaunchRequest {
            server_id: "srv1".to_string(),
            build_key: "buildA".to_string(),
            loader: "fabric".to_string(),
            channel: "stable".to_string(),
        })
        .await
        .expect("launch")
        .into_inner();
    assert!(!started.operation_id.is_empty());
    let mut pid = None;
    let mut last_state = None;
    for _ in 0..600 {
        let state = minecraft.get_game_state(Empty {}).await.expect("get_game_state").into_inner();
        last_state = Some(state.clone());
        if state.state == "running" {
            pid = Some(state.pid as u32);
            break;
        }
        if state.state == "failed" || state.state == "crashed" || state.state == "cancelled" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let pid = pid.expect(&format!("игра запустилась, последнее состояние: {last_state:?}"));
    runner.complete(
        pid,
        stardust_core::ports::process::ExitStatus { code: Some(1), signal: Some(11) },
    );
    let mut crashed = None;
    for _ in 0..600 {
        let state = minecraft.get_game_state(Empty {}).await.expect("get_game_state").into_inner();
        if state.state == "crashed" {
            crashed = Some(state);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let _ = crashed.expect("состояние crashed после fatal-выхода");

    let mut diagnostics = DiagnosticsServiceClient::connect(url.clone()).await.expect("diagnostics client");
    let pending = diagnostics
        .list_pending_crashes(Empty {})
        .await
        .expect("list_pending_crashes")
        .into_inner();
    assert_eq!(pending.crashes.len(), 1, "pending: {:?}", pending.crashes);
    let crash_id = pending.crashes[0].crash_id.clone();

    let report = diagnostics.retry_pending(Empty {}).await.expect("retry_pending").into_inner();
    assert_eq!(report.sent, 1);
    let all_requests = fake.requests();
    let uploads: Vec<&stardust_core::ports::fake::RecordedRequest> = all_requests
        .iter()
        .filter(|r| r.url.ends_with("/crashes"))
        .collect();
    assert_eq!(uploads.len(), 1);
    assert!(
        uploads[0].headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("x-crash-id") && v == &crash_id),
        "crash_id в заголовках загрузки: {:?}",
        uploads[0].headers
    );
    let after = diagnostics
        .list_pending_crashes(Empty {})
        .await
        .expect("list after retry")
        .into_inner();
    assert!(after.crashes.is_empty(), "после доставки pending пуст");

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn map_endpoint_and_diagnostics_snapshot_over_grpc() {
    use stardust_core::proto::diagnostics_service_client::DiagnosticsServiceClient;
    use stardust_core::proto::map_service_client::MapServiceClient;
    use stardust_core::proto::GetMapEndpointRequest;

    let (addr, dir, shutdown_tx, server) = start_test_server("map-endpoint").await;
    let url = format!("http://{addr}");

    let mut map = MapServiceClient::connect(url.clone())
        .await
        .expect("map client");
    let endpoint = map
        .get_map_endpoint(GetMapEndpointRequest {})
        .await
        .expect("get_map_endpoint")
        .into_inner();
    assert!(endpoint.enabled, "карта по умолчанию включена: {endpoint:?}");
    assert!(
        endpoint.proxy_url.starts_with("http://127.0.0.1:") && endpoint.proxy_url.ends_with("/map/"),
        "proxy_url локальный: {}",
        endpoint.proxy_url
    );
    assert!(endpoint.unavailable_reason.is_empty());

    let mut diagnostics = DiagnosticsServiceClient::connect(url.clone())
        .await
        .expect("diagnostics client");
    let snapshot = diagnostics
        .get_diagnostics_snapshot(Empty {})
        .await
        .expect("snapshot")
        .into_inner();
    let status = snapshot.server_status.expect("server_status присутствует");
    // Fake-апстрим пуст (нет маршрута /public/server-status) — честный
    // unavailable без фейкового ping.
    assert_eq!(status.unavailable_reason, "server_status.unavailable");
    assert_eq!(status.ping_ms, None);

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn demo_mode_serves_fixtures_over_grpc() {
    use stardust_core::proto::auth_service_client::AuthServiceClient;
    use stardust_core::proto::diagnostics_service_client::DiagnosticsServiceClient;
    use stardust_core::proto::map_service_client::MapServiceClient;
    use stardust_core::proto::GetMapEndpointRequest;

    let dir = temp_dir("demo-mode");
    let mut deps = test_deps(&dir);
    deps.demo_mode = true;
    // Недостижимый апстрим: demo обязан работать полностью локально.
    deps.server_url = "http://127.0.0.1:9".to_string();
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");

    let mut core = CoreServiceClient::connect(url.clone()).await.expect("core client");
    let version = core.get_version(Empty {}).await.expect("get_version").into_inner();
    assert_eq!(version.demo_mode, Some(true), "GetVersion обязан показывать demo");

    let mut auth = AuthServiceClient::connect(url.clone()).await.expect("auth client");
    let session = auth.get_session(Empty {}).await.expect("demo session").into_inner();
    assert!(session.authenticated);
    assert_eq!(session.profile.expect("demo profile").username, "DemoPlayer");

    let mut map = MapServiceClient::connect(url.clone()).await.expect("map client");
    let endpoint = map
        .get_map_endpoint(GetMapEndpointRequest {})
        .await
        .expect("demo map endpoint")
        .into_inner();
    assert!(!endpoint.enabled);
    assert_eq!(endpoint.unavailable_reason, "map.demo_mode");

    let mut diagnostics = DiagnosticsServiceClient::connect(url.clone())
        .await
        .expect("diagnostics client");
    let snapshot = diagnostics
        .get_diagnostics_snapshot(Empty {})
        .await
        .expect("demo snapshot")
        .into_inner();
    assert_eq!(snapshot.server_status.expect("demo status").ping_ms, Some(42));

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn achievements_live_unavailable_and_demo_fixture() {
    use stardust_core::proto::achievements_service_client::AchievementsServiceClient;
    use stardust_core::proto::{AchievementsSource, GetAchievementsRequest};

    // Live: честный unavailable, вкладка скрыта до обновления сервера/мода.
    let (addr, dir, shutdown_tx, server) = start_test_server("achievements-live").await;
    let url = format!("http://{addr}");
    let mut client = AchievementsServiceClient::connect(url.clone()).await.expect("achievements client");
    let live = client
        .get_achievements(GetAchievementsRequest {})
        .await
        .expect("live achievements")
        .into_inner();
    assert!(live.items.is_empty());
    assert_eq!(live.source, AchievementsSource::Unavailable as i32);
    assert_eq!(live.unavailable_reason, "achievements.server_not_updated");
    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);

    // Demo: фикстура для дизайна вкладки.
    let dir = temp_dir("achievements-demo");
    let mut deps = test_deps(&dir);
    deps.demo_mode = true;
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");
    let mut client = AchievementsServiceClient::connect(url.clone()).await.expect("achievements client");
    let demo = client
        .get_achievements(GetAchievementsRequest {})
        .await
        .expect("demo achievements")
        .into_inner();
    assert_eq!(demo.source, AchievementsSource::Demo as i32);
    assert_eq!(demo.items.len(), 1205);
    assert!(demo.items.iter().any(|i| i.hidden));
    assert!(
        demo.items.iter().any(|i| i.reward_items.iter().any(|r| r.id.contains("elytra"))),
        "elytra в reward_items"
    );
    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn assets_demo_png_and_live_honest_error() {
    use stardust_core::proto::assets_service_client::AssetsServiceClient;
    use stardust_core::proto::{GetItemIconRequest, GetPlayerSkinRequest};

    let dir = temp_dir("assets-demo");
    let mut deps = test_deps(&dir);
    deps.demo_mode = true;
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");
    let mut assets = AssetsServiceClient::connect(url.clone()).await.expect("assets client");
    let skin = assets
        .get_player_skin(GetPlayerSkinRequest {
            username: Some("DemoPlayer".to_string()),
            uuid: None,
            head_only: false,
        })
        .await
        .expect("demo skin")
        .into_inner();
    assert_eq!(&skin.skin_png[..8], b"\x89PNG\r\n\x1a\n", "PNG сигнатура");
    let icon = assets
        .get_item_icon(GetItemIconRequest {
            version: "1.21.1".to_string(),
            item_id: "minecraft:diamond_sword".to_string(),
        })
        .await
        .expect("demo icon")
        .into_inner();
    assert_eq!(&icon.png[..8], b"\x89PNG\r\n\x1a\n");
    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);

    // Live без маршрутов апстрима — честная ошибка, не фейк.
    let (addr, dir, shutdown_tx, server) = start_test_server("assets-live").await;
    let url = format!("http://{addr}");
    let mut assets = AssetsServiceClient::connect(url.clone()).await.expect("assets client");
    let err = assets
        .get_player_skin(GetPlayerSkinRequest {
            username: Some("Steve".to_string()),
            uuid: None,
            head_only: false,
        })
        .await
        .expect_err("live без сети обязан ошибиться честно");
    assert!(!err.message().is_empty());
    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn core_survives_parent_exit_and_sighup() {
    use stardust_core::proto::core_service_client::CoreServiceClient;
    use std::process::Command as StdCommand;

    let bin = env!("CARGO_BIN_EXE_stardust-core");
    let dir = temp_dir("survives-parent");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind probe");
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    // Короткоживущий родитель: sh стартует ядро в фоне и сразу умирает;
    // ядро пересиротевает к init и обязано продолжить отвечать.
    let script = format!(
        "STARDUST_DATA_DIR={} STARDUST_GRPC_ADDR=127.0.0.1:{port} {bin} >/dev/null 2>&1 & echo $!",
        dir.display()
    );
    let out = StdCommand::new("sh").arg("-c").arg(&script).output().expect("spawn wrapper");
    let pid: i32 = String::from_utf8_lossy(&out.stdout).trim().parse().expect("core pid");

    let url = format!("http://127.0.0.1:{port}");
    let mut healthy = false;
    for _ in 0..100 {
        if let Ok(mut client) = CoreServiceClient::connect(url.clone()).await {
            if let Ok(health) = client.health(Empty {}).await {
                if health.into_inner().serving {
                    healthy = true;
                    break;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(healthy, "ядро должно отвечать после смерти родителя");

    // SIGHUP (закрытие терминала/родителя) не должен убивать ядро.
    let _ = StdCommand::new("kill").arg("-HUP").arg(pid.to_string()).status();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut client = CoreServiceClient::connect(url.clone()).await.expect("reconnect after SIGHUP");
    let health = client.health(Empty {}).await.expect("health после SIGHUP").into_inner();
    assert!(health.serving, "ядро живо после SIGHUP");

    let _ = StdCommand::new("kill").arg("-TERM").arg(pid.to_string()).status();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn client_log_ingest_visible_in_subscribe() {
    use futures_util::StreamExt as _;
    use stardust_core::proto::log_service_client::LogServiceClient;
    use stardust_core::proto::{
        ClientLogEntry, IngestClientLogsRequest, LogFilter as ProtoLogFilter, LogSource,
        LogSubscribeRequest,
    };

    let (addr, dir, shutdown_tx, server) = start_test_server("log-ingest").await;
    let url = format!("http://{addr}");
    let mut logs = LogServiceClient::connect(url.clone()).await.expect("logs client");
    let resp = logs
        .ingest_client_logs(IngestClientLogsRequest {
            launcher: "StardustMac/1.0".to_string(),
            entries: vec![ClientLogEntry {
                timestamp_ms: 42,
                level: "warn".to_string(),
                source: "launcher".to_string(),
                target: "ui".to_string(),
                message: "hello token=supersecretvalue world".to_string(),
            }],
        })
        .await
        .expect("ingest")
        .into_inner();
    assert_eq!(resp.accepted, 1);
    assert_eq!(resp.redacted, 1);

    let mut stream = logs
        .subscribe_logs(LogSubscribeRequest {
            filter: Some(ProtoLogFilter {
                source: Some(LogSource::Launcher as i32),
                ..Default::default()
            }),
            cursor_seq: 0,
        })
        .await
        .expect("subscribe")
        .into_inner();
    let first = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("первая запись вовремя")
        .expect("есть запись")
        .expect("ok запись");
    assert_eq!(first.source, LogSource::Launcher as i32);
    assert!(first.message.contains("[REDACTED]"), "секрет отредактирован: {}", first.message);
    assert!(!first.message.contains("supersecretvalue"));

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn passkey_live_backend_not_implemented() {
    use prost::Message as _;
    use stardust_core::proto::auth_service_client::AuthServiceClient;
    use stardust_core::proto::{ErrorInfo, StartPasskeyLoginRequest};

    let (addr, dir, shutdown_tx, server) = start_test_server("passkey-live").await;
    let url = format!("http://{addr}");
    let mut auth = AuthServiceClient::connect(url.clone()).await.expect("auth client");
    let err = auth
        .start_passkey_login(StartPasskeyLoginRequest {})
        .await
        .expect_err("live пасс-кей до бэкенда обязан честно ошибиться");
    let info = ErrorInfo::decode(err.details()).expect("ErrorInfo в деталях");
    assert_eq!(info.code, "passkey.backend_not_implemented");
    // Telegram-вход (passwordless) при этом не сломан — живой путь.
    let session = auth.get_session(Empty {}).await.expect("session").into_inner();
    assert!(!session.authenticated, "live без логина сессии нет");
    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_api_surfaces_over_grpc_in_demo() {
    use stardust_core::proto::account_service_client::AccountServiceClient;
    use stardust_core::proto::diagnostics_service_client::DiagnosticsServiceClient;
    use stardust_core::proto::minecraft_service_client::MinecraftServiceClient;
    use stardust_core::proto::modpack_service_client::ModpackServiceClient;
    use stardust_core::proto::{PasswordlessRequest, SettingsPatch};

    let dir = temp_dir("new-apis-demo");
    let mut deps = test_deps(&dir);
    deps.demo_mode = true;
    let (addr, shutdown_tx, server) = start_server_with_deps(deps).await;
    let url = format!("http://{addr}");
    let channel = tonic::transport::Channel::from_shared(url)
        .expect("url")
        .connect()
        .await
        .expect("connect");

    // Installed Java list: фикстуры demo с версиями и источниками.
    let mut minecraft = MinecraftServiceClient::new(channel.clone());
    let java = minecraft
        .list_java_runtimes(Empty {})
        .await
        .expect("list java")
        .into_inner();
    assert_eq!(java.runtimes.len(), 3);
    assert_eq!(java.runtimes[0].source, "managed");
    assert_eq!(java.runtimes[0].version_string, "21.0.5");
    assert_eq!(java.runtimes[2].source, "system");

    // Шейдеры/ресурспаки инстанса (demo).
    let mut modpack = ModpackServiceClient::new(channel.clone());
    let packs = modpack
        .list_pack_files(GetInstanceRequest {
            server_id: "srv".to_string(),
            build_key: "main".to_string(),
            loader: "fabric".to_string(),
            channel: "stable".to_string(),
        })
        .await
        .expect("list packs")
        .into_inner();
    assert_eq!(packs.files.len(), 2);
    assert_eq!(packs.files[0].kind, "shaderpacks");
    assert!(packs.files[0].in_manifest);
    assert_eq!(packs.files[0].size_bytes, Some(8_400_000));

    // Crash history: дата + severity + summary у demo-записи.
    let mut diagnostics = DiagnosticsServiceClient::new(channel.clone());
    let history = diagnostics
        .get_crash_analysis_history(Empty {})
        .await
        .expect("crash history")
        .into_inner();
    assert_eq!(history.entries.len(), 1);
    assert_eq!(history.entries[0].severity, "high");
    assert!(history.entries[0].recorded_at_ms > 0);
    assert!(!history.entries[0].summary.is_empty());

    // Последний заход из профиля аккаунта.
    let mut account = AccountServiceClient::new(channel.clone());
    let profile = account.get_profile(Empty {}).await.expect("profile").into_inner();
    assert_eq!(profile.last_joined_at.as_deref(), Some("2026-12-08T14:20:00+03:00"));
    assert_eq!(profile.playtime_secs, Some(36_000));

    // Память/Java/прокси персистятся в настройках ядра.
    let mut settings = SettingsServiceClient::new(channel.clone());
    let updated = settings
        .update_settings(SettingsPatch {
            memory_mb: Some(6144),
            java_provider: Some("system".to_string()),
            proxy_type: Some("builtin".to_string()),
            ..Default::default()
        })
        .await
        .expect("patch settings")
        .into_inner();
    assert_eq!(updated.memory_mb, 6144);
    assert_eq!(updated.java_provider, "system");
    assert_eq!(updated.proxy_type, "builtin");

    // Сброс пароля: challenge_id виден клиенту в снапшоте операции.
    let mut auth = AuthServiceClient::new(channel.clone());
    let started = auth
        .start_password_reset(PasswordlessRequest { username: "DemoPlayer".to_string() })
        .await
        .expect("start reset")
        .into_inner();
    let mut stream = auth
        .subscribe_operation(SubscribeOperationRequest {
            operation_id: started.operation_id.clone(),
            from_seq: 0,
        })
        .await
        .expect("subscribe reset")
        .into_inner();
    let mut challenge = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while challenge.is_none() && tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_secs(1), stream.next()).await {
            Ok(Some(Ok(snap))) => challenge = snap.challenge_id,
            Ok(Some(Err(_))) | Ok(None) => break,
            Err(_) => {}
        }
    }
    assert_eq!(challenge.as_deref(), Some("demo-reset-challenge"));

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn crash_history_falls_back_to_local_reports_without_server_endpoint() {
    use stardust_core::proto::diagnostics_service_client::DiagnosticsServiceClient;

    let (addr, dir, shutdown_tx, server) = start_test_server("crash-local").await;
    // Локальный crash-report в инстансе (серверный /api/crash-history в
    // live-тесте недоступен: сессии нет, бэкенд фейковый и молчит).
    let reports = dir.join("instances/s1/main/fabric/crash-reports");
    std::fs::create_dir_all(&reports).expect("crash-reports dir");
    std::fs::write(
        reports.join("crash-2026-12-08_14.20.33-client.txt"),
        b"---- report ----\njava.lang.IllegalStateException: broken widget\n",
    )
    .expect("crash report file");

    let url = format!("http://{addr}");
    let channel = tonic::transport::Channel::from_shared(url)
        .expect("url")
        .connect()
        .await
        .expect("connect");
    let mut diagnostics = DiagnosticsServiceClient::new(channel);
    let history = diagnostics
        .get_crash_analysis_history(Empty {})
        .await
        .expect("crash history")
        .into_inner();
    assert_eq!(history.unavailable_reason, "crash_history.local_only");
    assert_eq!(history.entries.len(), 1);
    let entry = &history.entries[0];
    assert_eq!(entry.source, "local");
    assert_eq!(entry.status, "local");
    assert_eq!(entry.severity, "", "AI-разбора у локальной записи нет");
    assert_eq!(entry.summary, "java.lang.IllegalStateException: broken widget");
    assert!(entry.recorded_at_ms > 0, "дата из mtime/имени файла: {}", entry.recorded_at_ms);

    stop_server(shutdown_tx, server).await;
    let _ = std::fs::remove_dir_all(&dir);
}
