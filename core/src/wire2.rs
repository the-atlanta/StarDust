use std::sync::Arc;

use stardust_core::ports::clock::SystemClock;
use stardust_core::ports::SystemIdGen;
use stardust_core::CoreDeps;

use crate::wire::BuiltCore;

pub async fn finish(built: BuiltCore) -> Result<(), Box<dyn std::error::Error>> {
    let BuiltCore {
        addr, backend, fs, paths, runner, registry, pool, local_store, settings, logs,
        secret_store, auth, modpack, launch, java_resolver, diagnostics, server_url,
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
        server_api_legacy,
        demo_mode,
    };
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
    stardust_core::serve(addr, deps, async {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("stardust-core останавливается");
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "ядро не смогло поднять gRPC-сервер");
        err
    })?;

    Ok(())
}
