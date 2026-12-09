use super::*;

impl LaunchActor {
    pub async fn launch(&self, req: LaunchRequestDomain) -> Result<String> {
        // Гейты до любых скачиваний и до регистрации операции.
        {
            let guard = self.inner.lock().await;
            if guard.snapshot.state.is_active() {
                return Err(DomainError::new(ErrorKind::Busy, "launch.busy", true));
            }
        }
        let info = self.load_manifest(&req).await?;
        let manifest = info.manifest.clone();
        if info.source == crate::modpack::manifest::ManifestSource::Cached
            && (info.cache_age_ms as i64) > OFFLINE_STALE_LIMIT_MS
        {
            return Err(DomainError::new(
                ErrorKind::OfflineStaleCache,
                "launch.offline_cache_expired",
                false,
            ));
        }
        // Конфликт модов — предупреждение, не отказ (решение владелицы):
        // запуск продолжается, причины уходят в snapshot/операцию и лог.
        let conflict_warnings: Vec<String> = self
            .gate_conflicts(&req, &manifest)
            .await?
            .into_iter()
            .map(|(_, reason)| reason)
            .collect();
        self.warn_conflicts(&conflict_warnings);
        let instance_dir = self.deps.paths.instance_dir(&req.instance_key);
        if self.fs_exists(&instance_dir.join("external-blocked.json")).await {
            return Err(DomainError::new(
                ErrorKind::Conflict,
                "launch.external_blocked",
                false,
            ));
        }
        // Неподдерживаемый загрузчик отклоняем до загрузок.
        let _installer = loader_installer(&manifest.loader)?;
        if let Some(profile) = self.deps.session.get_session().await? {
            if profile.banned {
                return Err(DomainError::new(ErrorKind::Banned, "launch.banned", false));
            }
        }

        let op_id = self.deps.registry.register("launch");
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut guard = self.inner.lock().await;
            guard.cancel_flag = Some(flag.clone());
            guard.current_sync_op = None;
        }
        self.set_snapshot(LaunchSnapshot {
            state: LaunchState::CheckingEnv,
            phase: "launch.checking_env".to_string(),
            progress: 0.0,
            operation_id: Some(op_id.clone()),
            pid: None,
            error: None,
            offline_stale: info.cache_age_ms
                > crate::modpack::manifest::MANIFEST_FRESH_TTL_MS as u64,
            warnings: conflict_warnings.clone(),
        })
        .await;

        self.deps.registry.set_warnings(&op_id, conflict_warnings.clone());
        let actor = self.clone();
        let op_for_task = op_id.clone();
        tokio::spawn(async move {
            actor.run_launch(op_for_task, req, flag).await;
        });
        Ok(op_id)
    }

    pub(super) async fn fs_exists(&self, path: &std::path::Path) -> bool {
        self.deps.fs.exists(path).await
    }

    pub async fn cancel(&self, operation_id: &str) -> Result<()> {
        let (flag, sync_op, pid) = {
            let guard = self.inner.lock().await;
            if guard.snapshot.operation_id.as_deref() != Some(operation_id) {
                return Err(DomainError::new(
                    ErrorKind::NotFound,
                    "launch.operation_not_found",
                    false,
                ));
            }
            (
                guard.cancel_flag.clone(),
                guard.current_sync_op.clone(),
                guard.snapshot.pid,
            )
        };
        if let Some(flag) = &flag {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(sync_op) = &sync_op {
            let _ = self.deps.sync.cancel_sync(sync_op).await;
        }
        if let Some(pid) = pid {
            self.update_snapshot(|snap| {
                snap.state = LaunchState::Stopping;
                snap.phase = "launch.stopping".to_string();
            })
            .await;
            let _ = self.deps.runner.kill(pid).await;
        }
        Ok(())
    }

    pub(super) async fn fail(
        &self,
        op_id: &str,
        err: DomainError,
        phase: &'static str,
    ) {
        self.deps.registry.set_phase(op_id, phase, 0.0);
        self.update_snapshot(|snap| {
            snap.state = LaunchState::Failed;
            snap.phase = phase.to_string();
            snap.error = Some(err.clone());
        })
        .await;
        self.deps
            .registry
            .finish(op_id, "failed", Some(err.with_operation(op_id.to_string())));
    }

    pub(super) async fn finish_cancelled(&self, op_id: &str) {
        self.deps.registry.set_phase(op_id, "launch.cancelled", 0.0);
        let err = DomainError::new(ErrorKind::Cancelled, "launch.cancelled", false)
            .with_operation(op_id.to_string());
        self.update_snapshot(|snap| {
            snap.state = LaunchState::Cancelled;
            snap.phase = "launch.cancelled".to_string();
            snap.error = Some(err.clone());
        })
        .await;
        self.deps.registry.finish(op_id, "cancelled", Some(err));
    }

    /// Восстановление после рестарта ядра: живая игра — adopt + watcher,
    /// мёртвая/переиспользованная — pending-session в очередь (без токена тоже).
    pub async fn recover_on_start(&self, secret: &dyn crate::ports::secret::SecretStore) -> Result<()> {
        let Some(recovered) = self.deps.guard.recover_on_start().await? else {
            return Ok(());
        };
        let Some(key) = crate::modpack::executor::parse_instance_key_string(&recovered.instance_key)
        else {
            let _ = self.deps.guard.clear().await;
            return Ok(());
        };
        match self.deps.guard.check_alive().await {
            Ok(ProcessAlive::Alive(info)) => {
                let manifest = match self.deps.modpack.fetcher.state(&key).await {
                    Ok(Some(info)) => info.manifest,
                    _ => return Ok(()),
                };
                let flag = Arc::new(AtomicBool::new(false));
                {
                    let mut guard = self.inner.lock().await;
                    guard.cancel_flag = Some(flag.clone());
                    guard.current_sync_op = None;
                }
                self.set_snapshot(LaunchSnapshot {
                    state: LaunchState::Running,
                    phase: "launch.running".to_string(),
                    progress: 1.0,
                    operation_id: Some(recovered.session_id.clone()),
                    pid: Some(info.pid),
                    error: None,
                    offline_stale: false,
                    warnings: Vec::new(),
                })
                .await;
                let actor = self.clone();
                let instance_dir = self.deps.paths.instance_dir(&key);
                let op_id = recovered.session_id.clone();
                tokio::spawn(async move {
                    actor
                        .watch(
                            op_id,
                            info.pid,
                            instance_dir,
                            recovered.launched_at_ms,
                            flag,
                            key,
                            String::new(),
                            manifest,
                        )
                        .await;
                });
                Ok(())
            }
            _ => {
                if let Some(collector) = &self.deps.diagnostics {
                    let _ = crate::diagnostics::recover_session_to_pending(
                        recovered,
                        collector.queues(),
                        secret,
                    )
                    .await;
                }
                let _ = self.deps.guard.clear().await;
                Ok(())
            }
        }
    }
}
