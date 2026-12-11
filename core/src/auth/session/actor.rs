use super::*;
use super::flow::execute_flow;

impl SessionActor {
    /// Подключает diagnostics-коллектор: после успешного логина запускает drain.
    pub fn set_diagnostics(&self, collector: Arc<crate::diagnostics::CrashCollector>) {
        *self
            .inner
            .diagnostics
            .lock()
            .expect("SessionActor diagnostics mutex отравлен") = Some(collector);
    }

    pub fn spawn(
        secret: Arc<dyn SecretStore>,
        api: AuthApi,
        fs: Arc<dyn FileSystem>,
        paths: DataPaths,
        clock: Arc<dyn Clock>,
        registry: Arc<OperationRegistry>,
    ) -> Self {
        Self::spawn_with_store(
            secret,
            api,
            fs,
            paths,
            clock,
            registry,
            Arc::new(InMemoryLocalStore::new()),
            Arc::new(SystemIdGen),
            None,
        )
    }

    /// Полная конструкция: LocalStore для `device_id`, IdGen и опциональный
    /// LogHub для auth-событий без секретов.
    pub fn spawn_with_store(
        secret: Arc<dyn SecretStore>,
        api: AuthApi,
        fs: Arc<dyn FileSystem>,
        paths: DataPaths,
        clock: Arc<dyn Clock>,
        registry: Arc<OperationRegistry>,
        store: Arc<dyn LocalStore>,
        idgen: Arc<dyn IdGen>,
        logs: Option<Arc<LogHub>>,
    ) -> Self {
        Self {
            inner: Arc::new(SessionInner {
                secret,
                api,
                fs,
                paths,
                clock,
                registry,
                store,
                idgen,
                logs,
                op_lock: AsyncMutex::new(()),
                cancels: Mutex::new(HashMap::new()),
                challenges: Mutex::new(HashMap::new()),
                device_cache: Mutex::new(None),
                codes: Mutex::new(HashMap::new()),
                diagnostics: Mutex::new(None),
            }),
        }
    }

    fn start_flow(
        &self,
        flow: FlowKind,
        kind: &str,
        username: String,
        password: Option<String>,
    ) -> String {
        let op_id = self.inner.registry.register(kind);
        self.inner
            .cancels
            .lock()
            .expect("SessionActor cancels mutex отравлен")
            .insert(op_id.clone(), Arc::new(AtomicBool::new(false)));
        let inner = self.inner.clone();
        let op_for_task = op_id.clone();
        tokio::spawn(async move {
            execute_flow(inner, op_for_task, flow, username, password).await;
        });
        op_id
    }

    pub async fn login(&self, username: String, password: String) -> Result<String> {
        validate_username(&username)?;
        validate_password(&password)?;
        Ok(self.start_flow(FlowKind::Login, "auth.login", username, Some(password)))
    }

    pub async fn register(&self, username: String, password: String) -> Result<String> {
        validate_username(&username)?;
        validate_password(&password)?;
        Ok(self.start_flow(FlowKind::Register, "auth.register", username, Some(password)))
    }

    pub async fn start_passwordless(&self, username: String) -> Result<String> {
        validate_username(&username)?;
        Ok(self.start_flow(FlowKind::Passwordless, "auth.passwordless", username, None))
    }

    pub async fn start_password_reset(&self, username: String) -> Result<String> {
        validate_username(&username)?;
        Ok(self.start_flow(FlowKind::PasswordReset, "auth.password_reset", username, None))
    }

    pub async fn confirm_password_reset(
        &self,
        username: String,
        challenge_id: String,
        code: String,
        new_password: String,
    ) -> Result<()> {
        validate_username(&username)?;
        validate_password(&new_password)?;
        let known_purpose = self
            .inner
            .challenges
            .lock()
            .expect("SessionActor challenges mutex отравлен")
            .get(&challenge_id)
            .cloned();
        if let Some(purpose) = known_purpose {
            if purpose != PURPOSE_PASSWORD_RESET {
                return Err(DomainError::new(
                    ErrorKind::Conflict,
                    "auth.purpose_mismatch",
                    false,
                ));
            }
        }
        self.inner
            .api
            .confirm_password_reset(&ConfirmResetDto {
                challenge_id: challenge_id.clone(),
                username,
                code,
                new_password,
            })
            .await?;
        self.inner
            .challenges
            .lock()
            .expect("SessionActor challenges mutex отравлен")
            .remove(&challenge_id);
        Ok(())
    }

    pub async fn logout(&self) -> Result<()> {
        // Сначала останавливаем поллинги, затем отзыв на сервере (ошибка —
        // только лог), локальная чистка первична.
        {
            let cancels = self
                .inner
                .cancels
                .lock()
                .expect("SessionActor cancels mutex отравлен");
            for flag in cancels.values() {
                flag.store(true, Ordering::SeqCst);
            }
        }
        let token = self.find_any_access_token().await;
        if let Some(token) = token {
            if let Err(err) = self.inner.api.logout(&token).await {
                self.inner.log(
                    LogLevelDomain::Warn,
                    format!("auth: server logout failed code={}", err.code),
                );
            }
        }
        let _guard = self.inner.op_lock.lock().await;
        self.inner.clear_session_locked().await;
        Ok(())
    }

    async fn find_any_access_token(&self) -> Option<String> {
        let raw = self.inner.secret.get("session:current").await.ok().flatten()?;
        let current: CurrentIndex = serde_json::from_str(&raw).ok()?;
        for scope in ALL_SCOPES {
            let key = format!("session:{}:access:{}", current.profile_id, scope);
            if let Ok(Some(token)) = self.inner.secret.get(&key).await {
                return Some(token);
            }
        }
        None
    }

    pub async fn get_session(&self) -> Result<Option<Profile>> {
        Ok(self.inner.load_session().await?.map(|loaded| loaded.profile))
    }

    pub async fn cancel_operation(&self, operation_id: &str) -> Result<()> {
        let flag = self
            .inner
            .cancels
            .lock()
            .expect("SessionActor cancels mutex отравлен")
            .get(operation_id)
            .cloned();
        match flag {
            Some(flag) => {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            }
            None => {
                if self.inner.registry.snapshot(operation_id).is_some() {
                    Ok(())
                } else {
                    Err(DomainError::new(
                        ErrorKind::NotFound,
                        "auth.operation_not_found",
                        false,
                    ))
                }
            }
        }
    }

    pub async fn access_token(&self, scope: &str) -> Result<Option<String>> {
        self.inner.token_for_scope(scope).await
    }
}

#[async_trait::async_trait]
impl crate::modpack::manifest::ManifestTokenSource for SessionActor {
    async fn launcher_token(&self) -> Result<Option<String>> {
        self.access_token("launcher").await
    }
}
