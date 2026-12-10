//! stardust-core - локальный gRPC-демон ядра Stardust.
//!
//! Клиенты - тонкие оболочки: вся логика, состояние и секреты живут здесь.

pub mod assets;
pub mod auth;
pub mod backend;
pub mod config;
pub mod demo;
pub mod diagnostics;
pub mod downloader;
pub mod error;
pub mod gc;
pub mod java;
pub mod loaders;
pub mod logs;
pub mod map;
pub mod minecraft;
pub mod modpack;
pub mod modrinth;
pub mod operations;
pub mod paths;
pub mod ports;
pub mod services;
pub mod settings;
pub mod update;

/// Сгенерированные из `proto/` типы и трейты.
pub mod proto {
    tonic::include_proto!("stardust.core.v1");
}

pub use config::Config;
pub use settings::{Settings, SettingsActor, SettingsPatchDomain};

use std::net::SocketAddr;
use std::sync::Arc;

use auth::session::SessionActor;
use diagnostics::CrashCollector;
use java::resolver::JavaResolver;
use logs::LogHub;
use minecraft::launch::LaunchActor;
use operations::OperationRegistry;
use ports::secret::SecretStore;
use modpack::ModpackCore;
use proto::auth_service_server::AuthServiceServer;
use proto::core_service_server::CoreServiceServer;
use proto::diagnostics_service_server::DiagnosticsServiceServer;
use proto::log_service_server::LogServiceServer;
use proto::achievements_service_server::AchievementsServiceServer;
use proto::assets_service_server::AssetsServiceServer;
use proto::map_service_server::MapServiceServer;
use proto::minecraft_service_server::MinecraftServiceServer;
use proto::modpack_service_server::ModpackServiceServer;
use proto::settings_service_server::SettingsServiceServer;
use proto::update_service_server::UpdateServiceServer;
use services::{
    AssetsServiceImpl, AuthServiceImpl, CoreServiceImpl, DiagnosticsServiceImpl, LogServiceImpl,
    MapServiceImpl,
    MinecraftServiceImpl, ModpackServiceImpl, SettingsServiceImpl, UpdateServiceImpl,
};

/// Версия ядра из Cargo.
pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Версия контракта `stardust.core.v1`.
pub const PROTOCOL_VERSION: &str = "1";

/// Зависимости демона: актор настроек, реестр операций, секрет-стор.
/// Следующие слайсы добавляют поля аддитивно.
pub struct CoreDeps {
    pub settings: SettingsActor,
    pub registry: Arc<OperationRegistry>,
    pub secret_store: Arc<dyn SecretStore>,
    pub logs: Arc<LogHub>,
    pub auth: SessionActor,
    pub modpack: Arc<ModpackCore>,
    pub launch: LaunchActor,
    pub java: Arc<JavaResolver>,
    pub diagnostics: Arc<CrashCollector>,
    pub update: crate::update::actor::UpdateActor,
    pub paths: crate::paths::DataPaths,
    pub map: Arc<crate::map::MapProxy>,
    pub backend: Arc<backend::BackendClient>,
    pub server_url: String,
    pub server_api_legacy: bool,
    /// Demo-режим (`STARDUST_DEMO_MODE=1` в wire): Auth/Modpack/Minecraft/
    /// Logs/Diagnostics/Map отдают фикстуры, сеть не дёргается.
    pub demo_mode: bool,
}

/// Поднимает gRPC-сервер ядра на готовом листенере и работает до `shutdown`.
///
/// Листенер биндится вызывающим ДО спавна сервера: сокет уже слушает
/// (ядро принимает соединения в backlog), поэтому клиент не может получить
/// `Connection refused` из-за гонки старта (фикс флаки харнесса тестов).
pub async fn serve_with_listener(
    listener: tokio::net::TcpListener,
    deps: CoreDeps,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    // Диагноз смерти ядра: panic-hook пишет last-exit.json в data_dir.
    crate::logs::set_global_hub(deps.logs.clone());
    crate::diagnostics::last_exit::install_panic_hook(deps.paths.root.clone(), deps.logs.clone());
    // Автономность от родителя: SIGHUP игнорируем (закрытие терминала/
    // смерть лаунчера ядро не убивают; смерть фиксируем только по
    // SIGTERM/SIGINT и panic — диагностика в wire2/main shutdown).
    #[cfg(unix)]
    tokio::spawn(async {
        if let Ok(mut sighup) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())
        {
            while sighup.recv().await.is_some() {
                tracing::debug!("SIGHUP проигнорирован: ядро автономно");
            }
        }
    });
    // Demo-режим: никаких побочных эффектов реального мира на старте —
    // ни staging-sweep, ни recovery, ни drain в сеть.
    if !deps.demo_mode {
    if let Err(err) = deps.update.sweep_staging().await {
        tracing::warn!(code = %err.code, "update staging sweep не удался");
    }
    // Восстановление после рестарта ядра + drain при активной сессии (Task 5).
    if let Err(err) = deps.launch.recover_on_start(&*deps.secret_store).await {
        tracing::warn!(code = %err.code, "recover_on_start не удался");
    }
    }
    if !deps.demo_mode && matches!(deps.auth.get_session().await, Ok(Some(_))) {
        if let Err(err) = crate::diagnostics::drain_all(
            deps.diagnostics.queues().as_ref(),
            &deps.diagnostics,
            deps.diagnostics.telemetry().as_ref(),
        )
        .await
        {
            tracing::warn!(code = %err.code, "startup drain не удался");
        }
    }
    if deps.demo_mode {
        tracing::info!("demo mode: фикстурные сервисы (Auth/Modpack/Minecraft/Logs/Diagnostics/Map)");
        tonic::transport::Server::builder()
            .add_service(CoreServiceServer::new(CoreServiceImpl::new(
                deps.registry.clone(),
                deps.secret_store.clone(),
                deps.demo_mode,
                Some(deps.launch.clone()),
            )))
            .add_service(SettingsServiceServer::new(SettingsServiceImpl::new(
                Arc::new(deps.settings),
            )))
            .add_service(LogServiceServer::new(demo::logs::DemoLogService::new(deps.logs.clone())))
            .add_service(AuthServiceServer::new(demo::auth::DemoAuthService::new(
                deps.registry.clone(),
            )))
            .add_service(ModpackServiceServer::new(demo::modpack::DemoModpackService::new(
                deps.registry.clone(),
            )))
            .add_service(MinecraftServiceServer::new(demo::minecraft::DemoMinecraftService::new(
                deps.registry.clone(),
            )))
            .add_service(UpdateServiceServer::new(UpdateServiceImpl::new(
                deps.update.clone(),
                deps.registry.clone(),
            )))
            .add_service(DiagnosticsServiceServer::new(demo::diagnostics::DemoDiagnosticsService::new(
                deps.paths.clone(),
            )))
            .add_service(MapServiceServer::new(demo::map::DemoMapService))
            .add_service(AchievementsServiceServer::new(demo::achievements::DemoAchievementsService))
            .add_service(AssetsServiceServer::new(demo::assets::DemoAssetsService))
            .serve_with_incoming_shutdown(
                tonic::transport::server::TcpIncoming::from(listener),
                shutdown,
            )
            .await?;
    } else {
        let assets = Arc::new(crate::assets::LiveAssets::new(
            deps.backend.clone(),
            deps.paths.clone(),
            Arc::new(crate::ports::RealFileSystem::new()),
        ));
        tonic::transport::Server::builder()
            .add_service(CoreServiceServer::new(CoreServiceImpl::new(
                deps.registry.clone(),
                deps.secret_store.clone(),
                deps.demo_mode,
                Some(deps.launch.clone()),
            )))
            .add_service(SettingsServiceServer::new(SettingsServiceImpl::new(
                Arc::new(deps.settings),
            )))
            .add_service(LogServiceServer::new(LogServiceImpl::new(
                deps.logs.clone(),
                Some(deps.diagnostics.telemetry().clone()),
            )))
            .add_service(AuthServiceServer::new(AuthServiceImpl::new(
                deps.auth.clone(),
                deps.registry.clone(),
            )))
            .add_service(ModpackServiceServer::new(ModpackServiceImpl::new(
                deps.modpack.clone(),
                deps.registry.clone(),
            )))
            .add_service(MinecraftServiceServer::new(MinecraftServiceImpl::new(
                deps.launch.clone(),
                deps.registry.clone(),
                deps.java.clone(),
                deps.modpack.clone(),
            )))
            .add_service(UpdateServiceServer::new(UpdateServiceImpl::new(
                deps.update.clone(),
                deps.registry.clone(),
            )))
            .add_service(DiagnosticsServiceServer::new(DiagnosticsServiceImpl::new(
                deps.diagnostics.queues().clone(),
                deps.diagnostics.clone(),
                deps.diagnostics.telemetry().clone(),
                deps.paths.clone(),
                deps.secret_store.clone(),
                deps.backend.clone(),
                deps.server_url.clone(),
                deps.server_api_legacy,
            )))
            .add_service(MapServiceServer::new(MapServiceImpl::new(deps.map.clone())))
            .add_service(AchievementsServiceServer::new(services::AchievementsServiceImpl))
            .add_service(AssetsServiceServer::new(AssetsServiceImpl::new(assets)))
            .serve_with_incoming_shutdown(
                tonic::transport::server::TcpIncoming::from(listener),
                shutdown,
            )
            .await?;
    }

    // Graceful drain: новые соединения уже не принимаются (listener
    // закрыт shutdown'ом tonic); ждём завершения активных операций
    // с таймаутом — дальше только внешняя эскалация (force kill).
    {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !deps.registry.busy_kinds().is_empty() && std::time::Instant::now() < deadline {
            tracing::trace!(busy = ?deps.registry.busy_kinds(), "graceful drain: ждём операции");
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        tracing::trace!(busy = ?deps.registry.busy_kinds(), "graceful drain: завершён");
        let still_busy = deps.registry.busy_kinds();
        if !still_busy.is_empty() {
            tracing::warn!(busy = ?still_busy, "graceful drain timeout: выход с активными операциями");
        }
    }

    Ok(())
}

/// Поднимает gRPC-сервер ядра и работает до `shutdown` (продакшен-путь:
/// биндит адрес сам и делегирует в `serve_with_listener`).
pub async fn serve(
    addr: SocketAddr,
    deps: CoreDeps,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    serve_with_listener(listener, deps, shutdown).await
}
