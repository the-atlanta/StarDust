use super::*;

pub(super) async fn run_sync(actor: GameDirActor, deps: SyncDeps, op_id: String, key: InstanceKey, channel: String) {
    let registry = deps.registry.clone();
    let finish_failed = |actor: &GameDirActor, err: DomainError, phase: &'static str| {
        let actor = actor.clone();
        let registry = registry.clone();
        let op_id = op_id.clone();
        let key = key.clone();
        async move {
            registry.set_phase(&op_id, phase, 0.0);
            registry.finish(&op_id, "failed", Some(err.with_operation(op_id.clone())));
            actor.cleanup_sync(&key, &op_id).await;
        }
    };

    let preload = match &deps.settings {
        Some(settings) => match settings.get().await {
            Ok(snapshot) => {
                deps.pool.resize(snapshot.download_concurrency.max(1) as usize);
                snapshot.preload_disabled_mods
            }
            Err(_) => false,
        },
        // Без настроек лимит пула не трогаем (конструктор вызывающего решает).
        None => false,
    };

    registry.set_phase(&op_id, "sync.fetching_manifest", 0.1);
    let info = match deps.fetcher.fetch(&key, &channel).await {
        Ok(info) => info,
        Err(err) => {
            finish_failed(&actor, err, "sync.failed").await;
            return;
        }
    };
    let manifest = info.manifest;
    let executor = SyncExecutor::new(
        extended_downloader(&deps, actor.fs.clone(), &manifest),
        actor.fs.clone(),
        actor.paths.clone(),
        deps.sha_index.clone(),
        actor.clone(),
        deps.clock.clone(),
        deps.logs.clone(),
        deps.registry.clone(),
    );
    let journal = SyncJournal::new(deps.journal_store.clone(), &key, &op_id);

    let mut replans = 0usize;
    loop {
        replans += 1;
        if replans > 10 {
            finish_failed(
                &actor,
                DomainError::new(ErrorKind::Conflict, "sync.replan_loop", false),
                "sync.failed",
            )
            .await;
            return;
        }
        registry.set_phase(&op_id, "sync.planning", 0.2);
        let (filtered, actions, choices, present) =
            match actor.plan_actions_for(&deps, &key, &manifest).await {
                Ok(planned) => planned,
                Err(err) => {
                    finish_failed(&actor, err, "sync.failed").await;
                    return;
                }
            };
        match executor.apply(&key, &filtered, &actions, &journal).await {
            Ok(_report) => {
                let drained = actor.drain_queued(&key).await;
                if drained > 0 {
                    continue;
                }
                if preload {
                    registry.set_phase(&op_id, "sync.downloading", 0.9);
                    for file in &filtered.files {
                        if file.optional
                            && !is_enabled(file, &choices)
                            && !present.contains(&file.path)
                            && !present.contains(&dis_path(&file.path))
                        {
                            if let Err(err) =
                                executor.preload_one(&key, &filtered, file, &dis_path(&file.path)).await
                            {
                                tracing::warn!(code = %err.code, mod_id = %file.mod_id, "preload отключённого мода не удался");
                            }
                        }
                    }
                }
                registry.set_phase(&op_id, "sync.done", 1.0);
                registry.finish(&op_id, "succeeded", None);
                actor.cleanup_sync(&key, &op_id).await;
                return;
            }
            Err(err) if err.code == "sync.generation_changed" => {
                let _ = actor.drain_queued(&key).await;
                continue;
            }
            Err(err) if err.kind == ErrorKind::Cancelled => {
                registry.set_phase(&op_id, "sync.cancelled", 0.0);
                registry.finish(
                    &op_id,
                    "cancelled",
                    Some(err.with_operation(op_id.clone())),
                );
                actor.cleanup_sync(&key, &op_id).await;
                return;
            }
            Err(err) => {
                finish_failed(&actor, err, "sync.failed").await;
                return;
            }
        }
    }
}
