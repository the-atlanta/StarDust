use std::net::SocketAddr;
use std::sync::Arc;

use stardust_core::auth::api::AuthApi;
use stardust_core::auth::secret_store::secret_store_for_platform;
use stardust_core::auth::session::SessionActor;
use stardust_core::backend::{AllowlistPolicy, BackendClient, ReqwestHttpClient, SystemDnsResolver};
use stardust_core::logs::{LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain};
use stardust_core::operations::OperationRegistry;
use stardust_core::paths::DataPaths;
use stardust_core::ports::clock::SystemClock;
use stardust_core::ports::local_store::RedbLocalStore;
use stardust_core::ports::{FileSystem, RealFileSystem, SystemIdGen};
use stardust_core::settings::SettingsActor;
use stardust_core::{Config, CoreDeps};

pub(super) struct BuiltCore {
    pub(super) addr: SocketAddr,
    pub(super) backend: Arc<BackendClient>,
    pub(super) fs: Arc<dyn FileSystem>,
    pub(super) paths: DataPaths,
    pub(super) runner: Arc<dyn stardust_core::ports::process::ProcessRunner>,
    pub(super) registry: Arc<OperationRegistry>,
    pub(super) pool: Arc<stardust_core::downloader::DownloadPool>,
    pub(super) local_store: Arc<RedbLocalStore>,
    pub(super) settings: SettingsActor,
    pub(super) logs: Arc<LogHub>,
    pub(super) secret_store: Arc<dyn stardust_core::ports::secret::SecretStore>,
    pub(super) auth: SessionActor,
    pub(super) modpack: Arc<stardust_core::modpack::ModpackCore>,
    pub(super) launch: stardust_core::minecraft::launch::LaunchActor,
    pub(super) java_resolver: Arc<stardust_core::java::resolver::JavaResolver>,
    pub(super) diagnostics: Arc<stardust_core::diagnostics::CrashCollector>,
    pub(super) server_url: String,
    pub(super) server_api_legacy: bool,
    pub(super) map: Arc<stardust_core::map::MapProxy>,
    pub(super) demo_mode: bool,
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let built = build().await?;
    crate::wire2::finish(built).await
}

async fn build() -> Result<BuiltCore, Box<dyn std::error::Error>> {
    let config = Config::load()?;
    let addr: SocketAddr = config.grpc_addr.parse()?;

    tracing::info!(
        data_dir = %config.data_dir.display(),
        grpc_addr = %addr,
        "stardust-core запускается"
    );

    let paths = DataPaths::new(config.data_dir.clone());
    let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
    let settings = SettingsActor::spawn(fs.clone(), paths.settings());
    let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
    // Карта: локальный прокси стартует после создания backend (ниже). Место
    // под переменную — `map` собирается после `backend`.
    // macOS: Keychain, иначе (и при ошибке инициализации) — degraded-файл 0600.
    let secret_store = secret_store_for_platform(fs.clone(), &paths);
    let logs = Arc::new(LogHub::new(
        Arc::new(SystemClock),
        fs.clone(),
        paths.core_log(),
    ));
    logs.record(LogRecordInput {
        level: LogLevelDomain::Info,
        source: LogSourceDomain::Core,
        target: "stardust::core".to_string(),
        message: format!(
            "stardust-core starting, data_dir={}",
            config.data_dir.display()
        ),
        operation_id: None,
        instance_key: None,
        session_id: None,
    });
    // ServerApi: Legacy первым (решение владельца №16), New — конфигурацией.
    let server_url_parsed = url::Url::parse(&config.server_url)
        .map_err(|_| format!("STARDUST_SERVER_URL={:?} не парсится", config.server_url))?;
    let server_host = server_url_parsed
        .host_str()
        .map(|h| h.to_string())
        .unwrap_or_default();
    let allow_private_dev = server_url_parsed.scheme() == "http"
        && (server_host.eq_ignore_ascii_case("localhost")
            || server_host.parse::<std::net::IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false));
    let backend = Arc::new(BackendClient::new(
        Arc::new(ReqwestHttpClient::new()),
        AllowlistPolicy {
            allowed_hosts: vec![server_host],
            allow_private_dev,
        },
        Arc::new(SystemDnsResolver),
    ));
    // Локальный прокси карты: поднимается вместе с ядром на loopback.
    let map = stardust_core::map::MapProxy::new(backend.clone(), settings.clone());
    let api = if config.server_api_legacy {
        AuthApi::legacy_with_base_url(backend.clone(), config.server_url.clone())
    } else {
        AuthApi::with_base_url(backend.clone(), config.server_url.clone())
    };
    let local_store = Arc::new(RedbLocalStore::new(&paths.queue_store())?);
    let auth = SessionActor::spawn_with_store(
        secret_store.clone(),
        api,
        fs.clone(),
        paths.clone(),
        Arc::new(SystemClock),
        registry.clone(),
        local_store.clone(),
        Arc::new(SystemIdGen),
        Some(logs.clone()),
    );
    let manifest_token_source: Arc<dyn stardust_core::modpack::manifest::ManifestTokenSource> =
        Arc::new(auth.clone());
    let fetcher = Arc::new(stardust_core::modpack::manifest::ManifestFetcher::new(
        backend.clone(),
        fs.clone(),
        paths.clone(),
        Arc::new(SystemClock),
        config.server_url.clone(),
        manifest_token_source,
        if config.server_api_legacy {
            stardust_core::modpack::manifest::ManifestApiMode::Legacy
        } else {
            stardust_core::modpack::manifest::ManifestApiMode::New
        },
    ));
    let settings_snapshot = settings.get().await.unwrap_or_default();
    let pool = Arc::new(stardust_core::downloader::DownloadPool::new(
        settings_snapshot.download_concurrency.max(1) as usize,
    ));
    let modpack = Arc::new(stardust_core::modpack::ModpackCore {
        actor: stardust_core::modpack::actor::GameDirActor::spawn_with_sync(
            fs.clone(),
            paths.clone(),
            stardust_core::modpack::actor::SyncDeps {
                fetcher: fetcher.clone(),
                backend: backend.clone(),
                sha_index: Arc::new(stardust_core::modpack::sha_index::ShaIndexStore::new(
                    local_store.clone(),
                )),
                pool: pool.clone(),
                clock: Arc::new(SystemClock),
                idgen: Arc::new(SystemIdGen),
                registry: registry.clone(),
                logs: Some(logs.clone()),
                settings: Some(settings.clone()),
                journal_store: local_store.clone(),
            },
        ),
        fetcher,
    });
    let diag_mode = if config.server_api_legacy {
        stardust_core::diagnostics::DiagnosticsMode::Legacy
    } else {
        stardust_core::diagnostics::DiagnosticsMode::New
    };
    let diag_queues = Arc::new(stardust_core::diagnostics::queue::PendingQueues::new(
        local_store.clone(),
    ));
    let telemetry = Arc::new(
        stardust_core::diagnostics::telemetry::TelemetryUploader::with_uplink(
            local_store.clone(),
            backend.clone(),
            Arc::new(SystemClock),
            config.server_url.clone(),
            if config.server_api_legacy {
                stardust_core::diagnostics::telemetry::TelemetryMode::Legacy
            } else {
                stardust_core::diagnostics::telemetry::TelemetryMode::New
            },
        ),
    );
    let diagnostics = Arc::new(
        stardust_core::diagnostics::CrashCollector::new(
            diag_queues.clone(),
            fs.clone(),
            paths.clone(),
            telemetry.clone(),
        )
        .with_clock(Arc::new(SystemClock))
        .with_logs(logs.clone())
        .with_uplink(
            backend.clone(),
            config.server_url.clone(),
            diag_mode,
            Arc::new(auth.clone()),
        ),
    );
    auth.set_diagnostics(diagnostics.clone());
    let runner: Arc<dyn stardust_core::ports::process::ProcessRunner> =
        Arc::new(stardust_core::ports::process::RealProcessRunner::new());
    let java_backend = backend.with_extra_hosts(&[
        "api.adoptium.net".to_string(),
        "corretto.aws".to_string(),
    ]);
    let java_downloader = Arc::new(stardust_core::downloader::Downloader::new(
        java_backend,
        fs.clone(),
        Arc::new(SystemClock),
        Arc::new(SystemIdGen),
        pool.clone(),
    ));
    let java_resolver = Arc::new(stardust_core::java::resolver::JavaResolver::new(
        fs.clone(),
        java_downloader,
        paths.clone(),
        runner.clone(),
    ));
    let mojang_backend = backend.with_extra_hosts(&[
        "piston-meta.mojang.com".to_string(),
        "libraries.minecraft.net".to_string(),
        "resources.download.minecraft.net".to_string(),
        "piston-data.mojang.com".to_string(),
    ]);
    let catalog_downloader = Arc::new(stardust_core::downloader::Downloader::new(
        mojang_backend.clone(),
        fs.clone(),
        Arc::new(SystemClock),
        Arc::new(SystemIdGen),
        pool.clone(),
    ));
    let loaders_backend = backend.with_extra_hosts(&[
        "maven.fabricmc.net".to_string(),
        "maven.neoforged.net".to_string(),
    ]);
    let loaders_downloader = Arc::new(stardust_core::downloader::Downloader::new(
        loaders_backend,
        fs.clone(),
        Arc::new(SystemClock),
        Arc::new(SystemIdGen),
        pool.clone(),
    ));
    let guard = Arc::new(stardust_core::minecraft::process_guard::ProcessGuard::with_paths(
        local_store.clone(),
        fs.clone(),
        runner.clone(),
        Arc::new(SystemClock),
        paths.clone(),
    ));
    let launch = stardust_core::minecraft::launch::LaunchActor::spawn(
        stardust_core::minecraft::launch::LaunchDeps {
            sync: Arc::new(stardust_core::minecraft::launch::GameDirSyncPort {
                actor: modpack.actor.clone(),
            }),
            java: java_resolver.clone(),
            catalog: Arc::new(stardust_core::minecraft::catalog::MinecraftCatalog::new(
                mojang_backend,
                catalog_downloader,
                fs.clone(),
            )),
            downloader: loaders_downloader,
            runner: runner.clone(),
            guard,
            settings: settings.clone(),
            registry: registry.clone(),
            clock: Arc::new(SystemClock),
            session: auth.clone(),
            modpack: modpack.clone(),
            fs: fs.clone(),
            paths: paths.clone(),
            logs: Some(logs.clone()),
            diagnostics: Some(diagnostics.clone()),
        },
    );
    Ok(BuiltCore {
        addr,
        backend,
        fs,
        paths,
        runner,
        registry,
        pool,
        local_store,
        settings,
        logs,
        secret_store,
        auth,
        modpack,
        launch,
        java_resolver,
        diagnostics,
        server_url: config.server_url.clone(),
        server_api_legacy: config.server_api_legacy,
        map,
        demo_mode: matches!(std::env::var("STARDUST_DEMO_MODE").as_deref(), Ok("1") | Ok("true")),
    })
}
