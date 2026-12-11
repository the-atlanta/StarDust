//! Сборка `LaunchActor` и его downloader'ов (вынесено из `wire.rs`, лимит 300 строк).

use std::sync::Arc;

use stardust_core::auth::session::SessionActor;
use stardust_core::backend::BackendClient;
use stardust_core::logs::LogHub;
use stardust_core::operations::OperationRegistry;
use stardust_core::paths::DataPaths;
use stardust_core::ports::clock::SystemClock;
use stardust_core::ports::local_store::RedbLocalStore;
use stardust_core::ports::process::ProcessRunner;
use stardust_core::ports::{FileSystem, SystemIdGen};
use stardust_core::settings::SettingsActor;
use stardust_core::Config;

pub(super) struct LaunchParts<'a> {
    pub config: &'a Config,
    pub backend: Arc<BackendClient>,
    pub fs: Arc<dyn FileSystem>,
    pub paths: DataPaths,
    pub runner: Arc<dyn ProcessRunner>,
    pub registry: Arc<OperationRegistry>,
    pub pool: Arc<stardust_core::downloader::DownloadPool>,
    pub local_store: Arc<RedbLocalStore>,
    pub settings: SettingsActor,
    pub logs: Arc<LogHub>,
    pub auth: SessionActor,
    pub modpack: Arc<stardust_core::modpack::ModpackCore>,
    pub java_resolver: Arc<stardust_core::java::resolver::JavaResolver>,
    pub diagnostics: Arc<stardust_core::diagnostics::CrashCollector>,
}

pub(super) fn build_launch(
    parts: LaunchParts<'_>,
) -> Result<stardust_core::minecraft::launch::LaunchActor, Box<dyn std::error::Error>> {
    let LaunchParts {
        config, backend, fs, paths, runner, registry, pool, local_store, settings, logs, auth,
        modpack, java_resolver, diagnostics,
    } = parts;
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
        "meta.fabricmc.net".to_string(),
    ]);
    let auth_host = url::Url::parse(&config.auth_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .ok_or_else(|| format!("STARDUST_AUTH_URL={:?} не парсится", config.auth_url))?;
    let agent_backend = backend.with_extra_hosts(&[auth_host]);
    let agent = Arc::new(stardust_core::minecraft::launch::agent::YggAgent {
        backend: agent_backend.clone(),
        downloader: Arc::new(stardust_core::downloader::Downloader::new(
            agent_backend,
            fs.clone(),
            Arc::new(SystemClock),
            Arc::new(SystemIdGen),
            pool.clone(),
        )),
        fs: fs.clone(),
        server_url: config.server_url.clone(),
        auth_url: config.auth_url.clone(),
        dir: paths.root.join("agent"),
    });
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
            agent: Some(agent),
            external: Some(Arc::new(stardust_core::minecraft::launch::external::ExternalMods {
                backend: backend.clone(),
                auth_url: config.auth_url.clone(),
                token: Arc::new(auth.clone()),
                fs: fs.clone(),
                data_dir: paths.root.clone(),
            })),
            logs: Some(logs.clone()),
            diagnostics: Some(diagnostics.clone()),
        },
    );
    Ok(launch)
}
