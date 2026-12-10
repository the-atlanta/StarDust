use super::*;

impl LaunchActor {
    pub fn spawn(deps: LaunchDeps) -> Self {
        Self {
            deps: Arc::new(deps),
            inner: Arc::new(AsyncMutex::new(LaunchInnerState {
                snapshot: LaunchSnapshot::default(),
                subscribers: Vec::new(),
                cancel_flag: None,
                current_sync_op: None,
            })),
        }
    }

    pub(super) async fn set_snapshot(&self, snapshot: LaunchSnapshot) {
        let mut guard = self.inner.lock().await;
        guard.snapshot = snapshot.clone();
        guard
            .subscribers
            .retain(|tx| tx.try_send(snapshot.clone()).is_ok());
    }

    pub(super) async fn update_snapshot<F: FnOnce(&mut LaunchSnapshot)>(&self, f: F) {
        let snapshot = {
            let mut guard = self.inner.lock().await;
            f(&mut guard.snapshot);
            guard.snapshot.clone()
        };
        let mut guard = self.inner.lock().await;
        guard
            .subscribers
            .retain(|tx| tx.try_send(snapshot.clone()).is_ok());
    }

    pub async fn state(&self) -> LaunchSnapshot {
        self.inner.lock().await.snapshot.clone()
    }

    /// Синхронная проверка «игра запущена» для Health/safe_to_stop:
    /// при контеншне локажа консервативно отвечаем true.
    pub fn is_running(&self) -> bool {
        match self.inner.try_lock() {
            Ok(guard) => guard.snapshot.state == LaunchState::Running,
            Err(_) => true,
        }
    }

    pub async fn subscribe_state(&self) -> mpsc::Receiver<LaunchSnapshot> {
        let (tx, rx) = mpsc::channel(64);
        let current = {
            let mut guard = self.inner.lock().await;
            let current = guard.snapshot.clone();
            guard.subscribers.push(tx.clone());
            current
        };
        let _ = tx.try_send(current);
        rx
    }

    pub(super) fn phase(registry: &OperationRegistry, op: &str, phase: &str, progress: f64) {
        registry.set_phase(op, phase, progress);
    }

    pub(super) async fn load_manifest(
        &self,
        req: &LaunchRequestDomain,
    ) -> Result<crate::modpack::manifest::ManifestStateInfo> {
        let fetcher = self.deps.modpack.fetcher.clone();
        let info = match fetcher.state(&req.instance_key).await? {
            Some(info)
                if req.channel.is_empty() || info.manifest.channel == req.channel =>
            {
                info
            }
            _ => fetcher.fetch(&req.instance_key, &req.channel).await?,
        };
        Ok(info)
    }

    pub(super) fn warn_conflicts(&self, reasons: &[String]) {
        if let Some(hub) = &self.deps.logs {
            for reason in reasons {
                hub.record(crate::logs::LogRecordInput {
                    level: crate::logs::LogLevelDomain::Warn,
                    source: crate::logs::LogSourceDomain::Core,
                    target: "stardust::launch".to_string(),
                    message: format!("launch conflict warning: {reason}"),
                    operation_id: None,
                    instance_key: None,
                    session_id: None,
                });
            }
        }
    }

    pub(super) async fn gate_conflicts(
        &self,
        req: &LaunchRequestDomain,
        manifest: &crate::modpack::manifest::Manifest,
    ) -> Result<Vec<(String, String)>> {
        let choices = self
            .deps
            .modpack
            .actor
            .get_choices(&req.instance_key, manifest)
            .await?;
        let selected = self
            .deps
            .modpack
            .actor
            .selected_profile(&req.instance_key)
            .await?;
        let filtered = filter_manifest_for_profile(manifest, selected.as_deref());
        let conflicts = resolve_conflicts(&filtered, &choices);
        let mut out = Vec::new();
        for action in &conflicts {
            if let crate::modpack::planner::PlanAction::BlockConflict { mod_id, reason } = action {
                if !out.iter().any(|(id, _)| id == mod_id) {
                    out.push((mod_id.clone(), reason.clone()));
                }
            }
        }
        Ok(out)
    }

    pub async fn prepare_launch(&self, req: LaunchRequestDomain) -> Result<LaunchPrepareInfo> {
        let info = self.load_manifest(&req).await?;
        let conflicts = self.gate_conflicts(&req, &info.manifest).await?;
        Ok(LaunchPrepareInfo {
            offline_stale: info.cache_age_ms > crate::modpack::manifest::MANIFEST_FRESH_TTL_MS as u64,
            cache_age_ms: info.cache_age_ms,
            mc_version: info.manifest.mc_version.clone(),
            loader: info.manifest.loader.as_str().to_string(),
            conflicts: conflicts.into_iter().map(|(id, _)| id).collect(),
        })
    }
}
