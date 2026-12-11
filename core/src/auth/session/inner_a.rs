use super::*;

impl SessionInner {
    pub(super) fn log(&self, level: LogLevelDomain, message: String) {
        if let Some(hub) = &self.logs {
            hub.record(LogRecordInput {
                level,
                source: LogSourceDomain::Core,
                target: "stardust::auth".to_string(),
                message,
                operation_id: None,
                instance_key: None,
                session_id: None,
            });
        }
    }

    pub(super) fn spawn_drain_after_login(&self) {
        let collector = {
            let guard = self.diagnostics.lock().expect("SessionActor diagnostics mutex отравлен");
            guard.clone()
        };
        if let Some(collector) = collector {
            let queues = collector.queues().clone();
            let telemetry = collector.telemetry().clone();
            tokio::spawn(async move {
                if let Err(err) =
                    crate::diagnostics::drain_all(queues.as_ref(), &collector, telemetry.as_ref())
                        .await
                {
                    tracing::warn!(code = %err.code, "drain_all после логина не удался");
                }
            });
        }
    }

    pub(super) fn desync<T>(&self, context: &str) -> Result<T> {
        self.log(
            LogLevelDomain::Warn,
            format!("auth session_desync: {context}"),
        );
        Err(DomainError::new(ErrorKind::CorruptState, "auth.session_desync", false))
    }

    pub(super) fn cancelled(&self, op_id: &str) -> bool {
        self.cancels
            .lock()
            .expect("SessionActor cancels mutex отравлен")
            .get(op_id)
            .map(|flag| flag.load(Ordering::SeqCst))
            .unwrap_or(false)
    }

    pub(super) fn cleanup_op(&self, op_id: &str) {
        self.cancels
            .lock()
            .expect("SessionActor cancels mutex отравлен")
            .remove(op_id);
        self.codes
            .lock()
            .expect("SessionActor codes mutex отравлен")
            .remove(op_id);
    }

    pub(super) fn set_phase(&self, op_id: &str, phase: &str, progress: f64) {
        self.registry.set_phase(op_id, phase, progress);
    }

    pub(super) fn finish_failed(&self, op_id: &str, err: DomainError, phase: &str) {
        self.set_phase(op_id, phase, 0.0);
        self.registry
            .finish(op_id, "failed", Some(err.with_operation(op_id.to_string())));
        self.cleanup_op(op_id);
    }

    pub(super) fn finish_succeeded(&self, op_id: &str) {
        self.set_phase(op_id, "auth.authenticated", 1.0);
        self.registry.finish(op_id, "succeeded", None);
        self.cleanup_op(op_id);
    }

    pub(super) fn finish_cancelled(&self, op_id: &str) {
        self.set_phase(op_id, "auth.cancelled", 0.0);
        let err = DomainError::new(ErrorKind::Cancelled, "auth.cancelled", false)
            .with_operation(op_id.to_string());
        self.registry.finish(op_id, "cancelled", Some(err));
        self.cleanup_op(op_id);
    }

    pub(super) async fn device_id(&self) -> Result<String> {
        if let Some(cached) = self
            .device_cache
            .lock()
            .expect("SessionActor device mutex отравлен")
            .clone()
        {
            return Ok(cached);
        }
        let device_id = match self.store.get("auth", "device_id").await? {
            Some(bytes) => String::from_utf8(bytes).map_err(|_| {
                DomainError::new(ErrorKind::CorruptState, "auth.device_id_corrupt", false)
            })?,
            None => {
                let generated = self.idgen.uuid();
                self.store
                    .put("auth", "device_id", generated.as_bytes())
                    .await?;
                generated
            }
        };
        *self
            .device_cache
            .lock()
            .expect("SessionActor device mutex отравлен") = Some(device_id.clone());
        Ok(device_id)
    }

    pub(super) async fn load_session(&self) -> Result<Option<LoadedSession>> {
        let current_raw = match self.secret.get("session:current").await? {
            Some(raw) => raw,
            None => {
                // Живой профиль-кэш без индекса в SecretStore — рассинхрон.
                return match self.fs.read(&self.paths.profile_cache()).await {
                    Ok(_) => self.desync("profile cache exists without session:current"),
                    Err(err) if err.kind == ErrorKind::NotFound => Ok(None),
                    Err(err) => Err(err),
                };
            }
        };
        let current: CurrentIndex = match serde_json::from_str(&current_raw) {
            Ok(parsed) => parsed,
            Err(_) => return self.desync("session:current повреждён"),
        };
        let cache_raw = match self.fs.read(&self.paths.profile_cache()).await {
            Ok(bytes) => bytes,
            Err(err) if err.kind == ErrorKind::NotFound => {
                return self.desync("session:current есть, profile-cache отсутствует")
            }
            Err(err) => return Err(err),
        };
        let cache: CacheFile = match serde_json::from_slice(&cache_raw) {
            Ok(parsed) => parsed,
            Err(_) => return self.desync("profile-cache повреждён"),
        };
        if cache.profile_id != current.profile_id || cache.generation != current.generation {
            return self.desync("profile-cache generation/profile не совпадает с SecretStore");
        }
        Ok(Some(LoadedSession {
            profile: Profile {
                profile_id: cache.profile.profile_id,
                username: cache.profile.username,
                banned: cache.profile.banned,
                generation: cache.generation,
            },
            expires: cache.access_expires_at_ms,
        }))
    }

    pub(super) async fn store_tokens_locked(&self, tokens: &TokenBundle) -> Result<()> {
        let profile = &tokens.profile;
        // Нечитаемый прежний индекс (другая сборка ядра) не блокирует вход.
        let previous: Option<CurrentIndex> = match self.secret.get("session:current").await {
            Ok(Some(raw)) => serde_json::from_str(&raw).ok(),
            Ok(None) => None,
            Err(err) => {
                self.log(
                    LogLevelDomain::Warn,
                    format!("auth: previous session unreadable code={}", err.code),
                );
                None
            }
        };
        let generation = match &previous {
            Some(prev) if prev.profile_id == profile.profile_id => prev.generation,
            Some(prev) => prev.generation + 1,
            None => 1,
        };
        if let Some(prev) = &previous {
            if prev.profile_id != profile.profile_id {
                for scope in ALL_SCOPES {
                    let _ = self
                        .secret
                        .delete(&format!("session:{}:access:{}", prev.profile_id, scope))
                        .await;
                }
                let _ = self
                    .secret
                    .delete(&format!("session:{}:refresh:device", prev.profile_id))
                    .await;
            }
        }
        for (scope, token) in &tokens.access {
            self.secret
                .set(&format!("session:{}:access:{}", profile.profile_id, scope), token)
                .await?;
        }
        if tokens.refresh_token.is_empty() {
            let _ = self
                .secret
                .delete(&format!("session:{}:refresh:device", profile.profile_id))
                .await;
        } else {
            self.secret
                .set(
                    &format!("session:{}:refresh:device", profile.profile_id),
                    &tokens.refresh_token,
                )
                .await?;
        }
        let current = CurrentIndex {
            profile_id: profile.profile_id.clone(),
            generation,
        };
        self.secret
            .set(
                "session:current",
                &serde_json::to_string(&current).expect("CurrentIndex сериализуется"),
            )
            .await?;
        let cache = CacheFile {
            profile_id: profile.profile_id.clone(),
            generation,
            profile: profile.clone(),
            access_expires_at_ms: tokens.access_expires_at_ms.clone(),
        };
        let bytes = serde_json::to_vec(&cache).expect("CacheFile сериализуется");
        self.fs
            .write_atomic(&self.paths.profile_cache(), &bytes, 0o600)
            .await?;
        Ok(())
    }

    pub(super) async fn rename_cached(&self, username: &str) -> Result<()> {
        let _guard = self.op_lock.lock().await;
        let raw = self.fs.read(&self.paths.profile_cache()).await?;
        let mut cache: CacheFile = serde_json::from_slice(&raw).map_err(|_| {
            DomainError::new(ErrorKind::CorruptState, "auth.session_desync", false)
        })?;
        cache.profile.username = username.to_string();
        let bytes = serde_json::to_vec(&cache).expect("CacheFile сериализуется");
        self.fs.write_atomic(&self.paths.profile_cache(), &bytes, 0o600).await
    }

    pub(super) async fn store_tokens(&self, tokens: &TokenBundle) -> Result<()> {
        let _guard = self.op_lock.lock().await;
        self.store_tokens_locked(tokens).await
    }

    pub(super) async fn clear_session_locked(&self) {
        if let Ok(Some(raw)) = self.secret.get("session:current").await {
            if let Ok(current) = serde_json::from_str::<CurrentIndex>(&raw) {
                for scope in ALL_SCOPES {
                    let _ = self
                        .secret
                        .delete(&format!("session:{}:access:{}", current.profile_id, scope))
                        .await;
                }
                let _ = self
                    .secret
                    .delete(&format!("session:{}:refresh:device", current.profile_id))
                    .await;
            }
        }
        let _ = self.secret.delete("session:current").await;
        match self.fs.remove(&self.paths.profile_cache()).await {
            Ok(()) => {}
            Err(err) if err.kind == ErrorKind::NotFound => {}
            Err(err) => {
                self.log(
                    LogLevelDomain::Warn,
                    format!("auth: не удалось удалить profile-cache code={}", err.code),
                );
            }
        }
    }

}
