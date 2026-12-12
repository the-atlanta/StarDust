use std::sync::Arc;

use stardust_core::ports::clock::SystemClock;
use stardust_core::ports::SystemIdGen;
use stardust_core::CoreDeps;

use crate::wire::BuiltCore;

pub async fn finish(built: BuiltCore) -> Result<(), Box<dyn std::error::Error>> {
    let BuiltCore {
        addr, backend, fs, paths, runner, registry, pool, local_store, settings, logs,
        secret_store, auth, modpack, launch, java_resolver, diagnostics, server_url, auth_url,
        server_api_legacy, map, demo_mode,
    } = built;
    let update = stardust_core::update::actor::UpdateActor::spawn(
        stardust_core::update::actor::UpdateDeps {
            backend: backend.clone(),
            fs: fs.clone(),
            paths: paths.clone(),
            runner: runner.clone(),
            registry: registry.clone(),
            clock: Arc::new(SystemClock),
            idgen: Arc::new(SystemIdGen),
            pool: pool.clone(),
            store: local_store.clone(),
            settings: settings.clone(),
            binary_path: std::env::current_exe()
                .unwrap_or_else(|_| paths.updates_dir().join("stardust-core")),
            current_version: stardust_core::CORE_VERSION.to_string(),
            base_url: server_url.clone(),
            mode: if server_api_legacy {
                stardust_core::update::actor::UpdateMode::Legacy
            } else {
                stardust_core::update::actor::UpdateMode::New
            },
            logs: Some(logs.clone()),
        },
    );
    let shutdown_logs = logs.clone();
    let shutdown_paths = paths.clone();
    let deps = CoreDeps {
        settings,
        registry,
        secret_store,
        logs,
        auth,
        modpack,
        launch,
        java: java_resolver,
        diagnostics,
        update,
        paths: paths.clone(),
        map,
        backend,
        server_url,
        auth_url,
        server_api_legacy,
        demo_mode,
    };
    let started = std::time::Instant::now();
    match stardust_core::gc::run_local_gc(fs.clone(), &paths, &*local_store, &SystemClock).await {
        Ok(report) => {
            tracing::info!(
                removed_temps = report.removed_temps,
                removed_staging = report.removed_staging,
                removed_instances = report.removed_instances.len(),
                removed_runtimes = report.removed_runtimes.len(),
                evicted_cache_bytes = report.evicted_cache_bytes,
                "local GC завершён при старте"
            );
        }
        Err(err) => {
            tracing::warn!(code = %err.code, "local GC при старте не удался");
        }
    }
    tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "старт: local GC");
    stardust_core::serve(addr, deps, async move {
        let signal_name = wait_for_shutdown_signal().await;
        tracing::info!("stardust-core останавливается ({signal_name})");
        use stardust_core::ports::clock::Clock as _;
        stardust_core::diagnostics::last_exit::write_sync(
            &shutdown_paths.root,
            &stardust_core::diagnostics::last_exit::LastExitInfo {
                reason: format!("signal: {signal_name}"),
                signal: Some(signal_name.to_string()),
                at_ms: SystemClock.now_ms(),
                core_version: stardust_core::CORE_VERSION.to_string(),
                log_tail: stardust_core::diagnostics::last_exit::tail_from_hub(&shutdown_logs, &shutdown_paths.root, stardust_core::diagnostics::last_exit::LAST_EXIT_TAIL_LIMIT),
            },
        );
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "ядро не смогло поднять gRPC-сервер");
        err
    })?;

    Ok(())
}

/// Только SIGINT/SIGTERM останавливают ядро (SIGHUP игнорируется в
/// serve — смерть родителя/терминала ядро не убивает).
async fn wait_for_shutdown_signal() -> &'static str {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => "SIGINT",
            _ = async { match term.as_mut() { Some(s) => { s.recv().await; }, None => std::future::pending::<()>().await } } => "SIGTERM",
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
        "SIGINT"
    }
}
