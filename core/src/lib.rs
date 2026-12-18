//! stardust-core - локальный gRPC-демон ядра Stardust.
//!
//! Клиенты - тонкие оболочки: вся логика, состояние и секреты живут здесь.

#![feature(
    specialization, sync_nonpoison, impl_trait_in_assoc_type, type_alias_impl_trait, try_blocks, default_field_values,
    nonpoison_mutex, mapped_lock_guards, duration_constants, duration_millis_float, option_get_or_try_insert_with,
    option_zip, option_reduce, map_try_insert, btree_cursors, btree_merge,
    btree_set_entry, range_intersect, sort_floats, iter_map_windows, iter_next_chunk,
    iter_array_chunks, try_with_capacity, iterator_try_collect, iterator_try_reduce, string_replace_in_place,
    path_absolute_method, unix_kill_process_group, process_setsid, async_for_loop, gen_blocks,
    once_cell_try, once_cell_get_mut, once_cell_try_insert, read_buf, likely_unlikely,
    portable_simd, float_minimum_maximum, float_mul_add_relaxed, slice_partial_sort_unstable, random,
    thread_sleep_until, future_join, integer_casts, integer_widen_truncate, widening_mul,
    cmp_minmax, vec_push_within_capacity, vec_fallible_shrink, allocator_ext, deque_extend_front,
    vec_deque_iter_as_slices, vec_deque_retain_range, vec_deque_extract_if, addr_parse_ascii, io_error_more,
    seek_stream_len, yeet_expr, never_patterns, deref_patterns, postfix_match,
    mut_ref, half_open_range_patterns_in_slices, guard_patterns, loop_match, move_expr,
    explicit_tail_calls, unsafe_fields, inherent_associated_types, associated_type_defaults, type_changing_struct_update,
    derive_from, checked_type_aliases, extern_item_impls, extern_item_default_impls, ergonomic_clones,
    unnamed_enum_variants, function_arg_const_generics, gca_min_const_items,
    generic_const_items, min_adt_const_params, adt_const_params, coroutines, coroutine_trait,
    fn_traits, unboxed_closures, tuple_trait, splat,
    contracts, profiling_marker_api, error_generic_member_access, maybe_uninit_fill, option_array_transpose,
    option_into_flat_iter, option_reference_flattening, iter_order_by, iter_partition_in_place, iter_advance_by,
    iter_intersperse, iter_is_partitioned, split_array, split_as_slice, concat_bytes,
    string_remove_matches, str_split_remainder, str_lines_remainder, path_trailing_sep, fs_media_dirs,
    move_trait, unsafe_binders, non_lifetime_binders,
    unsized_const_params, ref_pat_eat_one_layer_2024, extern_types
)]
#![allow(incomplete_features, unused_features)]

pub mod assets;
pub mod auth;
pub mod account;
pub mod backend;
pub mod config;
mod core_deps;
pub mod demo;
pub mod diagnostics;
pub mod downloader;
pub mod error;
pub mod gc;
pub mod java;
pub mod launcher_supervisor;
pub mod tray;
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
pub mod render;
pub mod stats;
pub mod update;

/// Сгенерированные из `proto/` типы и трейты.
pub mod proto {
    tonic::include_proto!("stardust.core.v1");
}

pub use config::Config;
pub use core_deps::CoreDeps;
pub use settings::{Settings, SettingsActor, SettingsPatchDomain};

use std::net::SocketAddr;
use std::sync::Arc;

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
    AssetsServiceImpl, AuthServiceImpl, CoreServiceImpl, DiagnosticsServiceImpl, LauncherServiceImpl,
    LogServiceImpl, MapServiceImpl, MinecraftServiceImpl, ModpackServiceImpl, SettingsServiceImpl,
    UpdateServiceImpl,
};

/// Версия ядра из Cargo.
pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Версия контракта `stardust.core.v1`.
pub const PROTOCOL_VERSION: &str = "1";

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
    crate::modpack::icons::init(
        deps.backend.clone(),
        Arc::new(crate::ports::file_system::RealFileSystem),
        deps.paths.root.clone(),
    );
    crate::diagnostics::last_exit::install_panic_hook(deps.paths.root.clone(), deps.logs.clone());
    // Супервизор лаунчеров: пути вариантов — из env-конфига ядра, не от клиента.
    let launcher_service = LauncherServiceImpl::from_deps(deps.registry.clone(), deps.launch.clone(), &deps.paths.root);
    tray::start(launcher_service.supervisor(), deps.launch.clone(), deps.paths.root.clone());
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
    let started = std::time::Instant::now();
    if !deps.demo_mode {
    if let Err(err) = deps.update.sweep_staging().await {
        tracing::warn!(code = %err.code, "update staging sweep не удался");
    }
    // Восстановление после рестарта ядра + drain при активной сессии (Task 5).
    tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "старт: update staging");
    if let Err(err) = deps.launch.recover_on_start(&*deps.secret_store).await {
        tracing::warn!(code = %err.code, "recover_on_start не удался");
    }
    }
    tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "старт: recover");
    // Отправка накопленных отчётов ходит в сеть — сервер её не ждёт.
    if !deps.demo_mode {
        let (auth, diagnostics) = (deps.auth.clone(), deps.diagnostics.clone());
        tokio::spawn(async move {
            if !matches!(auth.get_session().await, Ok(Some(_))) {
                return;
            }
            if let Err(err) = crate::diagnostics::drain_all(
                diagnostics.queues().as_ref(),
                &diagnostics,
                diagnostics.telemetry().as_ref(),
            )
            .await
            {
                tracing::warn!(code = %err.code, "startup drain не удался");
            }
        });
    }
    tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "старт: дальше сервер");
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
            .add_service(services::launcher::launcher_server(launcher_service))
            .add_service(AchievementsServiceServer::new(demo::achievements::DemoAchievementsService {
                root: deps.paths.root.clone(),
            }))
            .add_service(AssetsServiceServer::new(demo::assets::DemoAssetsService { root: deps.paths.root.clone() }))
            .add_service(proto::news_service_server::NewsServiceServer::new(
                demo::community::DemoNewsService,
            ))
            .add_service(proto::server_stats_service_server::ServerStatsServiceServer::new(
                demo::community::DemoServerStatsService,
            ))
            .add_service(proto::account_service_server::AccountServiceServer::new(
                demo::account::DemoAccountService,
            ))
            .serve_with_incoming_shutdown(
                tonic::transport::server::TcpIncoming::from(listener),
                shutdown,
            )
            .await?;
    } else {
        let site_stats = Arc::new(crate::stats::SiteStats::from_env(deps.backend.clone()));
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
            .add_service(services::packs::pack_server(&deps.modpack, &deps.paths, &deps.backend, &deps.server_url, deps.server_api_legacy))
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
            .add_service(services::launcher::launcher_server(launcher_service))
            .add_service(AchievementsServiceServer::new(services::AchievementsServiceImpl))
            .add_service(proto::news_service_server::NewsServiceServer::new(
                services::news::NewsServiceImpl::new(deps.backend.clone(), deps.server_url.clone()),
            ))
            .add_service(proto::account_service_server::AccountServiceServer::new(
                services::account::AccountServiceImpl::new(
                    crate::account::AccountApi::new(
                        deps.backend.clone(),
                        deps.auth.clone(),
                        deps.auth_url.clone(),
                    ),
                    assets.clone(),
                    crate::render::font::GameFont::new(deps.paths.root.clone()),
                    deps.auth_url.clone(),
                ),
            ))
            .add_service(AssetsServiceServer::new(AssetsServiceImpl::new(
                assets,
                deps.auth.clone(),
                deps.auth_url.clone(),
            )))
            .add_service(proto::server_stats_service_server::ServerStatsServiceServer::new(
                services::ServerStatsServiceImpl::new(site_stats),
            ))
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
