use super::*;

impl UpdateActor {
    pub fn spawn(deps: UpdateDeps) -> Self {
        Self {
            deps: Arc::new(deps),
            inner: Arc::new(AsyncMutex::new(UpdateInner {
                state: UpdateState::Idle,
                active_op: None,
                pending_dto: None,
                restart_requested: false,
                #[cfg(test)]
                fail_before_install: false,
            })),
        }
    }

    #[cfg(test)]
    pub async fn set_fail_before_install_for_test(&self, value: bool) {
        self.inner.lock().await.fail_before_install = value;
    }

    pub async fn state(&self) -> UpdateState {
        self.inner.lock().await.state
    }

    pub async fn restart_requested(&self) -> bool {
        self.inner.lock().await.restart_requested
    }

    pub(super) fn prev_path(&self) -> PathBuf {
        PathBuf::from(format!("{}.prev", self.deps.binary_path.display()))
    }

    pub(super) fn prev_sha_path(&self) -> PathBuf {
        PathBuf::from(format!("{}.prev.sha256", self.deps.binary_path.display()))
    }

    pub(super) fn legacy_unsupported() -> DomainError {
        DomainError::new(ErrorKind::UnsupportedLoader, "update.legacy_unsupported", false)
    }

    pub(super) async fn fetch_dto(&self, channel: UpdateChannel) -> Result<UpdateManifestDto> {
        let url = format!(
            "{}/updates/{}",
            self.deps.base_url.trim_end_matches('/'),
            channel.as_str()
        );
        self.deps
            .backend
            .execute_json::<UpdateManifestDto>(
                HttpRequest {
                    method: "GET".to_string(),
                    url,
                    headers: vec![],
                    body: None,
                },
                1024 * 1024,
            )
            .await
    }

    /// Полная проверка применимости dto (подпись/канал/версия/protocol/canary).
    pub(super) async fn eligible_dto(&self) -> Result<Option<UpdateManifestDto>> {
        let settings = self.deps.settings.get().await?;
        let channel = UpdateChannel::from_setting(&settings.update_channel);
        let dto = self.fetch_dto(channel).await?;
        verify_signature(UPDATE_PUBLIC_KEY_HEX, &dto)?;
        if dto.channel != channel.as_str() {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "update.channel_mismatch",
                false,
            ));
        }
        if compare_versions(&dto.min_protocol, crate::PROTOCOL_VERSION) == Ordering::Greater {
            tracing::warn!(
                min_protocol = %dto.min_protocol,
                "update требует более новый протокол ядра, пропускаем"
            );
            return Ok(None);
        }
        if compare_versions(&dto.version, &self.deps.current_version) != Ordering::Greater {
            return Ok(None);
        }
        if dto.channel == "canary" {
            let device_id = match self.deps.store.get("auth", "device_id").await? {
                Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                None => String::new(),
            };
            if !canary_eligible(&device_id, &dto.version, dto.rollout_percent) {
                return Ok(None);
            }
        }
        Ok(Some(dto))
    }

    pub async fn check(&self) -> Result<Option<UpdateInfo>> {
        if self.deps.mode == UpdateMode::Legacy {
            return Err(Self::legacy_unsupported());
        }
        let dto = match self.eligible_dto().await? {
            Some(dto) => dto,
            None => return Ok(None),
        };
        let info = UpdateInfo {
            version: dto.version.clone(),
            channel: UpdateChannel::from_setting(&dto.channel),
            sha256: dto.sha256.clone(),
            size: 0,
            mandatory: dto.mandatory,
        };
        self.inner.lock().await.pending_dto = Some(dto);
        Ok(Some(info))
    }

    pub async fn start(&self) -> Result<String> {
        if self.deps.mode == UpdateMode::Legacy {
            return Err(Self::legacy_unsupported());
        }
        {
            let guard = self.inner.lock().await;
            if guard.active_op.is_some() {
                return Err(DomainError::new(ErrorKind::Busy, "update.busy", true));
            }
        }
        let op_id = self.deps.registry.register("update");
        {
            let mut guard = self.inner.lock().await;
            guard.active_op = Some(op_id.clone());
            guard.state = UpdateState::Checking;
        }
        let actor = self.clone();
        let op_for_task = op_id.clone();
        tokio::spawn(async move {
            actor.run_update(op_for_task).await;
        });
        Ok(op_id)
    }

    pub(super) async fn set_state(&self, state: UpdateState, registry: &OperationRegistry, op_id: &str, phase: &str, progress: f64) {
        registry.set_phase(op_id, phase, progress);
        self.inner.lock().await.state = state;
    }

    pub(super) async fn finish_failed(&self, op_id: &str, err: DomainError) {
        self.deps.registry.set_phase(op_id, "update.failed", 0.0);
        {
            let mut guard = self.inner.lock().await;
            guard.state = UpdateState::Failed;
            guard.active_op = None;
        }
        self.deps
            .registry
            .finish(op_id, "failed", Some(err.with_operation(op_id.to_string())));
    }
}
