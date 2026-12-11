use super::game_log::GameLog;
use super::*;

impl LaunchActor {
    pub(super) async fn read_log_tail(&self, instance_dir: &std::path::Path) -> Vec<String> {
        match self.deps.fs.read(&instance_dir.join("logs/latest.log")).await {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
                let start = lines.len().saturating_sub(200);
                lines[start..].to_vec()
            }
            Err(_) => Vec::new(),
        }
    }

    pub(super) async fn freshest_crash_report(&self, instance_dir: &std::path::Path) -> Option<i64> {
        let names = self
            .deps
            .fs
            .read_dir(&instance_dir.join("crash-reports"))
            .await
            .ok()?;
        let mut best: Option<i64> = None;
        for name in names {
            if let Ok(Some(meta)) = self
                .deps
                .fs
                .metadata(&instance_dir.join("crash-reports").join(name))
                .await
            {
                best = Some(match best {
                    Some(current) => current.max(meta.mtime_ms),
                    None => meta.mtime_ms,
                });
            }
        }
        best
    }

    pub(super) async fn build_crash_artifacts(
        &self,
        key: &InstanceKey,
        manifest: &crate::modpack::manifest::Manifest,
        java_version: &str,
        instance_dir: &std::path::Path,
    ) -> crate::diagnostics::bundle::CrashArtifacts {
        let latest_log_tail = self
            .deps
            .fs
            .read(&instance_dir.join("logs/latest.log"))
            .await
            .unwrap_or_default();
        let mut crash_reports = Vec::new();
        if let Ok(names) = self.deps.fs.read_dir(&instance_dir.join("crash-reports")).await {
            for name in names {
                crash_reports.push(instance_dir.join("crash-reports").join(name));
            }
        }
        let debug_log = {
            let candidate = instance_dir.join("logs/debug.log");
            if self.deps.fs.exists(&candidate).await {
                Some(candidate)
            } else {
                None
            }
        };
        let mut hs_err = Vec::new();
        if let Ok(names) = self.deps.fs.read_dir(instance_dir).await {
            for name in names {
                if name.starts_with("hs_err_pid") {
                    hs_err.push(instance_dir.join(name));
                }
            }
        }
        let choices = match self.deps.modpack.actor.get_choices(key, manifest).await {
            Ok(choices) => choices.enabled.into_iter().collect(),
            Err(_) => Vec::new(),
        };
        let manifest_cache_blake3 = match self.deps.fs.read(&self.deps.paths.manifest_cache(key)).await {
            Ok(bytes) => blake3::hash(&bytes).to_hex().to_string(),
            Err(_) => String::new(),
        };
        let mut artifacts = crate::diagnostics::bundle::CrashArtifacts {
            latest_log_tail,
            crash_reports,
            debug_log,
            hs_err,
            env: crate::diagnostics::bundle::BundleEnv {
                os: std::env::consts::OS.to_string(),
                java_version: java_version.to_string(),
                mc_version: manifest.mc_version.clone(),
                loader: manifest.loader.as_str().to_string(),
                mods: manifest.files.iter().map(|f| f.path.clone()).collect(),
                choices,
                manifest_cache_blake3,
                server_id: key.server_id.clone(),
                exit_code: None,
            },
        };
        if let Ok(names) = self.deps.fs.read_dir(&instance_dir.join("mods")).await {
            // Как в оригинале: имена всех jar в mods/, включая сторонние.
            let mut jars: Vec<String> = names.into_iter().filter(|n| n.ends_with(".jar")).collect();
            jars.sort();
            artifacts.env.mods = jars;
        }
        artifacts
    }

    pub(super) async fn watch(
        &self,
        op_id: String,
        pid: u32,
        instance_dir: PathBuf,
        started_at_ms: i64,
        flag: Arc<AtomicBool>,
        instance_key: InstanceKey,
        java_version: String,
        manifest: crate::modpack::manifest::Manifest,
    ) {
        let mut game_log = GameLog::new(&instance_dir, started_at_ms, &op_id);
        loop {
            if let Some(hub) = &self.deps.logs {
                game_log.poll(&*self.deps.fs, hub).await;
            }
            self.deps
                .clock
                .sleep(std::time::Duration::from_secs(2))
                .await;
            if flag.load(Ordering::SeqCst) {
                let _ = self.deps.runner.kill(pid).await;
                let _ = self.deps.guard.clear().await;
                self.update_snapshot(|snap| {
                    snap.state = LaunchState::Cancelled;
                    snap.phase = "launch.cancelled".to_string();
                    snap.pid = None;
                })
                .await;
                return;
            }
            let alive = self.deps.guard.check_alive().await.unwrap_or(ProcessAlive::UnknownPlatform);
            // try_wait раньше пробы: завершившийся, но не снятый дочерний
            // процесс (zombie) проба всё ещё считает живым.
            let exited = self.deps.runner.try_wait(pid).await.ok().flatten();
            if exited.is_none() && matches!(alive, ProcessAlive::Alive(_)) {
                let _ = self.deps.guard.heartbeat(&op_id).await;
                continue;
            }
            let should_finish = exited.is_some() || matches!(alive, ProcessAlive::Dead | ProcessAlive::ReusedPid);
            if !should_finish {
                continue;
            }
            let log_tail = self.read_log_tail(&instance_dir).await;
            let fresh = self.freshest_crash_report(&instance_dir).await;
            let outcome = classify_exit(&ExitInput {
                exit_code: exited.as_ref().and_then(|s| s.code),
                signal: exited.as_ref().and_then(|s| s.signal),
                log_tail: log_tail.clone(),
                fresh_crash_report_mtime_ms: fresh,
                started_at_ms,
            });
            let _ = self.deps.guard.clear().await;
            if let Some(hub) = &self.deps.logs {
                let crashed = matches!(outcome, LaunchOutcome::Crashed { .. });
                game_log.finish(&*self.deps.fs, hub, crashed).await;
            }
            match outcome {
                LaunchOutcome::Normal => {
                    if let Some(collector) = &self.deps.diagnostics {
                        let profile_id = self
                            .deps
                            .session
                            .get_session()
                            .await
                            .ok()
                            .flatten()
                            .map(|p| p.profile_id);
                        let ended_at_ms = self.deps.clock.now_ms();
                        let session = crate::diagnostics::queue::PendingSession {
                            session_id: op_id.clone(),
                            profile_id,
                            instance_key: instance_key.to_string(),
                            server_id: instance_key.server_id.clone(),
                            duration_s: ((ended_at_ms - started_at_ms) / 1000).max(0) as u64,
                            ended_at_ms,
                            attempts: 0,
                            state: crate::diagnostics::queue::PendingState::Queued,
                        };
                        if let Err(err) = collector.queues().enqueue_session(session).await {
                            tracing::warn!(code = %err.code, "pending-session не записан");
                        }
                    }
                    self.update_snapshot(|snap| {
                        snap.state = LaunchState::ExitedNormal;
                        snap.phase = "launch.exited".to_string();
                        snap.pid = None;
                    })
                    .await;
                }
                LaunchOutcome::Crashed { reason } => {
                    if let Some(collector) = &self.deps.diagnostics {
                        let artifacts = self
                            .build_crash_artifacts(&instance_key, &manifest, &java_version, &instance_dir)
                            .await;
                        let input = ExitInput {
                            exit_code: exited.as_ref().and_then(|s| s.code),
                            signal: exited.as_ref().and_then(|s| s.signal),
                            log_tail,
                            fresh_crash_report_mtime_ms: fresh,
                            started_at_ms,
                        };
                        if let Err(err) = collector
                            .maybe_collect(&op_id, &instance_key, &input, artifacts)
                            .await
                        {
                            tracing::warn!(code = %err.code, "crash collect не удался");
                        }
                    }
                    let mut err = DomainError::new(ErrorKind::Unspecified, "launch.crashed", false);
                    err.debug_ref = Some(reason);
                    self.update_snapshot(|snap| {
                        snap.state = LaunchState::Crashed;
                        snap.phase = "launch.crashed".to_string();
                        snap.error = Some(err);
                        snap.pid = None;
                    })
                    .await;
                }
            }
            return;
        }
    }
}
