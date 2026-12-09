//! Актор сессии: login/register/passwordless/reset как операции реестра,
//! scoped-токены только в SecretStore, профиль — в JSON-кэше (0600).
//!
//! Рассинхрон пары «токен+профиль» (нет `session:current` при живом кэше
//! или generation в кэше ≠ generation в SecretStore) — явный
//! `CorruptState/auth.session_desync` + событие лога, не `None`.
//! Токены наружу не возвращаются никем: только `operation_id` и профиль.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;

use crate::auth::api::{
    AuthApi, ChallengeDto, ConfirmResetDto, ProfileDto, TokenBundle, ALL_SCOPES,
    PURPOSE_LOGIN_2FA, PURPOSE_PASSWORDLESS, PURPOSE_PASSWORD_RESET,
};
use crate::error::{DomainError, ErrorKind, Result};
use crate::logs::{LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain};
use crate::operations::OperationRegistry;
use crate::paths::DataPaths;
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::fake::InMemoryLocalStore;
use crate::ports::idgen::{IdGen, SystemIdGen};
use crate::ports::local_store::LocalStore;
use crate::ports::secret::SecretStore;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub profile_id: String,
    pub username: String,
    pub banned: bool,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlowKind {
    Login,
    Register,
    Passwordless,
    PasswordReset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpectedPurpose {
    Login,
    Passwordless,
    Reset,
}

enum PollOutcome {
    Approved(TokenBundle),
    ApprovedNoTokens,
    Denied,
    Expired,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CurrentIndex {
    profile_id: String,
    generation: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheFile {
    profile_id: String,
    generation: u64,
    profile: ProfileDto,
    #[serde(default)]
    access_expires_at_ms: BTreeMap<String, i64>,
}

struct LoadedSession {
    profile: Profile,
    expires: BTreeMap<String, i64>,
}

pub struct SessionInner {
    secret: Arc<dyn SecretStore>,
    api: AuthApi,
    fs: Arc<dyn FileSystem>,
    paths: DataPaths,
    clock: Arc<dyn Clock>,
    registry: Arc<OperationRegistry>,
    store: Arc<dyn LocalStore>,
    idgen: Arc<dyn IdGen>,
    logs: Option<Arc<LogHub>>,
    op_lock: AsyncMutex<()>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    challenges: Mutex<HashMap<String, String>>,
    device_cache: Mutex<Option<String>>,
    diagnostics: Mutex<Option<Arc<crate::diagnostics::CrashCollector>>>,
}

#[derive(Clone)]
pub struct SessionActor {
    inner: Arc<SessionInner>,
}

fn validate_username(username: &str) -> Result<()> {
    let valid = (3..=16).contains(&username.len())
        && username
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid {
        return Err(DomainError::new(ErrorKind::InvalidInput, "auth.invalid_username", false));
    }
    Ok(())
}

fn validate_password(password: &str) -> Result<()> {
    if !(6..=512).contains(&password.len()) {
        return Err(DomainError::new(ErrorKind::InvalidInput, "auth.invalid_password", false));
    }
    Ok(())
}

impl SessionInner {
    fn log(&self, level: LogLevelDomain, message: String) {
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

    fn spawn_drain_after_login(&self) {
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

    fn desync<T>(&self, context: &str) -> Result<T> {
        self.log(
            LogLevelDomain::Warn,
            format!("auth session_desync: {context}"),
        );
        Err(DomainError::new(ErrorKind::CorruptState, "auth.session_desync", false))
    }

    fn cancelled(&self, op_id: &str) -> bool {
        self.cancels
            .lock()
            .expect("SessionActor cancels mutex отравлен")
            .get(op_id)
            .map(|flag| flag.load(Ordering::SeqCst))
            .unwrap_or(false)
    }

    fn cleanup_op(&self, op_id: &str) {
        self.cancels
            .lock()
            .expect("SessionActor cancels mutex отравлен")
            .remove(op_id);
    }

    fn set_phase(&self, op_id: &str, phase: &str, progress: f64) {
        self.registry.set_phase(op_id, phase, progress);
    }

    fn finish_failed(&self, op_id: &str, err: DomainError, phase: &str) {
        self.set_phase(op_id, phase, 0.0);
        self.registry
            .finish(op_id, "failed", Some(err.with_operation(op_id.to_string())));
        self.cleanup_op(op_id);
    }

    fn finish_succeeded(&self, op_id: &str) {
        self.set_phase(op_id, "auth.authenticated", 1.0);
        self.registry.finish(op_id, "succeeded", None);
        self.cleanup_op(op_id);
    }

    fn finish_cancelled(&self, op_id: &str) {
        self.set_phase(op_id, "auth.cancelled", 0.0);
        let err = DomainError::new(ErrorKind::Cancelled, "auth.cancelled", false)
            .with_operation(op_id.to_string());
        self.registry.finish(op_id, "cancelled", Some(err));
        self.cleanup_op(op_id);
    }

    async fn device_id(&self) -> Result<String> {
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

    async fn load_session(&self) -> Result<Option<LoadedSession>> {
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

    async fn store_tokens_locked(&self, tokens: &TokenBundle) -> Result<()> {
        let profile = &tokens.profile;
        let previous: Option<CurrentIndex> = match self.secret.get("session:current").await? {
            Some(raw) => serde_json::from_str(&raw).ok(),
            None => None,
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

    async fn store_tokens(&self, tokens: &TokenBundle) -> Result<()> {
        let _guard = self.op_lock.lock().await;
        self.store_tokens_locked(tokens).await
    }

    async fn clear_session_locked(&self) {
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

    async fn token_for_scope(&self, scope: &str) -> Result<Option<String>> {
        let loaded = match self.load_session().await? {
            Some(loaded) => loaded,
            None => return Ok(None),
        };
        let key = format!("session:{}:access:{}", loaded.profile.profile_id, scope);
        let token = match self.secret.get(&key).await? {
            Some(token) => token,
            None => return Ok(None),
        };
        let expires = loaded.expires.get(scope).copied().unwrap_or(0);
        if expires <= 0 || expires > self.clock.now_ms() {
            return Ok(Some(token));
        }
        // Истёк: ровно один автоматический refresh под op_lock.
        let _guard = self.op_lock.lock().await;
        let loaded = match self.load_session().await? {
            Some(loaded) => loaded,
            None => return Ok(None),
        };
        let key = format!("session:{}:access:{}", loaded.profile.profile_id, scope);
        let current_token = match self.secret.get(&key).await? {
            Some(token) => token,
            None => return Ok(None),
        };
        let expires = loaded.expires.get(scope).copied().unwrap_or(0);
        if expires <= 0 || expires > self.clock.now_ms() {
            return Ok(Some(current_token));
        }
        let refresh_key = format!("session:{}:refresh:device", loaded.profile.profile_id);
        let refresh_token = match self.secret.get(&refresh_key).await? {
            Some(token) => token,
            None => {
                self.clear_session_locked().await;
                return Ok(None);
            }
        };
        let device_id = self.device_id().await?;
        match self.api.refresh(&refresh_token, &device_id).await {
            Ok(bundle) => {
                self.store_tokens_locked(&bundle).await?;
                self.log(LogLevelDomain::Info, "auth: access token refreshed".to_string());
                let new_key = format!("session:{}:access:{}", bundle.profile.profile_id, scope);
                Ok(self.secret.get(&new_key).await?)
            }
            Err(err) if err.kind == ErrorKind::Unauthorized => {
                self.log(
                    LogLevelDomain::Warn,
                    "auth: refresh отклонён сервером, сессия очищена".to_string(),
                );
                self.clear_session_locked().await;
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }

    fn purpose_allowed(expected: ExpectedPurpose, purpose: &str) -> bool {
        if purpose.is_empty() {
            return true;
        }
        match expected {
            ExpectedPurpose::Login => matches!(
                purpose,
                "login" | PURPOSE_LOGIN_2FA | PURPOSE_PASSWORDLESS
            ),
            ExpectedPurpose::Passwordless => {
                matches!(purpose, PURPOSE_PASSWORDLESS | "login")
            }
            ExpectedPurpose::Reset => purpose == PURPOSE_PASSWORD_RESET,
        }
    }

    async fn poll_challenge(
        &self,
        op_id: &str,
        initial: &ChallengeDto,
        expected: ExpectedPurpose,
    ) -> std::result::Result<PollOutcome, DomainError> {
        let deadline_ms = if initial.expires_at_ms > 0 {
            initial.expires_at_ms
        } else {
            self.clock.now_ms() + 300_000
        };
        let mut backoff = std::time::Duration::from_secs(1);
        let mut attempt: u64 = 0;
        loop {
            if self.cancelled(op_id) {
                return Ok(PollOutcome::Cancelled);
            }
            match self.api.challenge(&initial.challenge_id).await {
                Ok(dto) => {
                    if !dto.challenge_id.is_empty() {
                        self.challenges
                            .lock()
                            .expect("SessionActor challenges mutex отравлен")
                            .insert(dto.challenge_id.clone(), dto.purpose.clone());
                    }
                    if !Self::purpose_allowed(expected, &dto.purpose) {
                        return Err(DomainError::new(
                            ErrorKind::Conflict,
                            "auth.purpose_mismatch",
                            false,
                        ));
                    }
                    match dto.status.to_lowercase().as_str() {
                        "denied" | "rejected" => return Ok(PollOutcome::Denied),
                        "expired" => return Ok(PollOutcome::Expired),
                        "approved" | "authenticated" => {
                            return Ok(match dto.tokens {
                                Some(tokens) => PollOutcome::Approved(tokens),
                                None => PollOutcome::ApprovedNoTokens,
                            })
                        }
                        _ => {}
                    }
                }
                Err(err) => match err.kind {
                    ErrorKind::NotFound => return Ok(PollOutcome::Expired),
                    ErrorKind::RateLimited | ErrorKind::NetworkTransient => {}
                    _ => return Err(err),
                },
            }
            if self.clock.now_ms() >= deadline_ms {
                return Ok(PollOutcome::Expired);
            }
            if self.cancelled(op_id) {
                return Ok(PollOutcome::Cancelled);
            }
            attempt += 1;
            let progress = (0.3 + (attempt as f64) * 0.05).min(0.9);
            self.set_phase(op_id, "auth.polling", progress);
            self.clock.sleep(backoff).await;
            backoff = (backoff * 2).min(std::time::Duration::from_secs(10));
        }
    }
}

async fn execute_flow(
    inner: Arc<SessionInner>,
    op_id: String,
    flow: FlowKind,
    username: String,
    password: Option<String>,
) {
    let device_id = match inner.device_id().await {
        Ok(id) => id,
        Err(err) => {
            inner.finish_failed(&op_id, err, "auth.failed");
            return;
        }
    };
    let start_result = match flow {
        FlowKind::Login => {
            inner
                .api
                .login(&username, password.as_deref().unwrap_or(""), &device_id)
                .await
        }
        FlowKind::Register => {
            inner
                .api
                .register(&username, password.as_deref().unwrap_or(""), &device_id)
                .await
        }
        FlowKind::Passwordless => inner.api.start_passwordless(&username, &device_id).await,
        FlowKind::PasswordReset => inner.api.start_password_reset(&username, &device_id).await,
    };
    let challenge = match start_result {
        Ok(challenge) => challenge,
        Err(err) => {
            inner.finish_failed(&op_id, err, "auth.failed");
            return;
        }
    };
    if !challenge.challenge_id.is_empty() {
        inner
            .challenges
            .lock()
            .expect("SessionActor challenges mutex отравлен")
            .insert(challenge.challenge_id.clone(), challenge.purpose.clone());
    }
    let is_reset = flow == FlowKind::PasswordReset;
    if !is_reset {
        if let Some(tokens) = &challenge.tokens {
            if inner.cancelled(&op_id) {
                inner.finish_cancelled(&op_id);
                return;
            }
            match inner.store_tokens(tokens).await {
                Ok(()) => {
                    inner.log(LogLevelDomain::Info, "auth: login succeeded".to_string());
                    inner.spawn_drain_after_login();
                    inner.finish_succeeded(&op_id);
                }
                Err(err) => inner.finish_failed(&op_id, err, "auth.failed"),
            }
            return;
        }
    }
    if challenge.challenge_id.is_empty() {
        inner.finish_failed(
            &op_id,
            DomainError::new(ErrorKind::IntegrityMismatch, "auth.challenge_missing_id", false),
            "auth.failed",
        );
        return;
    }
    inner.set_phase(&op_id, "auth.awaiting_telegram", 0.2);
    let expected = match flow {
        FlowKind::Passwordless => ExpectedPurpose::Passwordless,
        FlowKind::PasswordReset => ExpectedPurpose::Reset,
        _ => ExpectedPurpose::Login,
    };
    match inner.poll_challenge(&op_id, &challenge, expected).await {
        Ok(PollOutcome::Approved(tokens)) => {
            if is_reset {
                // Подтверждение сброса не создаёт сессию.
                inner.finish_succeeded(&op_id);
                return;
            }
            if inner.cancelled(&op_id) {
                inner.finish_cancelled(&op_id);
                return;
            }
            match inner.store_tokens(&tokens).await {
                Ok(()) => {
                    inner.log(LogLevelDomain::Info, "auth: login succeeded".to_string());
                    inner.spawn_drain_after_login();
                    inner.finish_succeeded(&op_id);
                }
                Err(err) => inner.finish_failed(&op_id, err, "auth.failed"),
            }
        }
        Ok(PollOutcome::ApprovedNoTokens) => {
            if is_reset {
                inner.finish_succeeded(&op_id);
            } else {
                inner.finish_failed(
                    &op_id,
                    DomainError::new(ErrorKind::IntegrityMismatch, "auth.challenge_no_tokens", false),
                    "auth.failed",
                );
            }
        }
        Ok(PollOutcome::Denied) => inner.finish_failed(
            &op_id,
            DomainError::new(ErrorKind::Unauthorized, "auth.denied", false),
            "auth.denied",
        ),
        Ok(PollOutcome::Expired) => inner.finish_failed(
            &op_id,
            DomainError::new(ErrorKind::InvalidInput, "auth.challenge_expired", true),
            "auth.expired",
        ),
        Ok(PollOutcome::Cancelled) => inner.finish_cancelled(&op_id),
        Err(err) => inner.finish_failed(&op_id, err, "auth.failed"),
    }
}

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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::auth::api::AuthApi;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::logs::LogFilter;
    use crate::operations::OperationSnapshotDomain;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{
        FakeDnsResolver, FakeFileSystem, FakeHttpClient, InMemoryLocalStore, InMemorySecretStore,
    };
    use crate::ports::idgen::DeterministicIdGen;
    use crate::ports::secret::SecretStore as _;

    fn hdr() -> Vec<(String, String)> {
        vec![("content-type".to_string(), "application/json".to_string())]
    }

    fn tokens_body(access: &str, refresh: &str, expires_ms: i64, banned: bool) -> Vec<u8> {
        format!(
            r#"{{"access":{{"launcher":"{access}","admin":"{access}","ygg":"{access}"}},"refresh_token":"{refresh}","access_expires_at_ms":{{"launcher":{expires_ms},"admin":{expires_ms},"ygg":{expires_ms}}},"profile":{{"profile_id":"u1","username":"Steve","banned":{banned}}}}}"#
        )
        .into_bytes()
    }

    fn challenge_body(
        challenge_id: &str,
        status: &str,
        purpose: &str,
        tokens: Option<Vec<u8>>,
        expires_ms: i64,
    ) -> Vec<u8> {
        let tokens_json = match tokens {
            Some(body) => String::from_utf8(body).unwrap(),
            None => "null".to_string(),
        };
        format!(
            r#"{{"challenge_id":"{challenge_id}","purpose":"{purpose}","status":"{status}","expires_at_ms":{expires_ms},"tokens":{tokens_json}}}"#
        )
        .into_bytes()
    }

    struct Harness {
        actor: SessionActor,
        registry: Arc<OperationRegistry>,
        secret: Arc<InMemorySecretStore>,
        fs: Arc<FakeFileSystem>,
        paths: DataPaths,
        clock: ManualClock,
        hub: Arc<LogHub>,
        fake: FakeHttpClient,
    }

    fn harness_with_api(fake: FakeHttpClient, api: AuthApi) -> Harness {
        let secret = Arc::new(InMemorySecretStore::default());
        let fs = Arc::new(FakeFileSystem::new());
        let paths = DataPaths::new(PathBuf::from("data"));
        let clock = ManualClock::new(1_000);
        let hub = Arc::new(LogHub::new(
            Arc::new(ManualClock::new(1_000)),
            fs.clone(),
            PathBuf::from("logs/core.log"),
        ));
        let registry = Arc::new(OperationRegistry::new(Arc::new(DeterministicIdGen::new(3))));
        let actor = SessionActor::spawn_with_store(
            secret.clone(),
            api,
            fs.clone(),
            paths.clone(),
            Arc::new(clock.clone()),
            registry.clone(),
            Arc::new(InMemoryLocalStore::new()),
            Arc::new(DeterministicIdGen::new(11)),
            Some(hub.clone()),
        );
        Harness {
            actor,
            registry,
            secret,
            fs,
            paths,
            clock,
            hub,
            fake,
        }
    }

    fn harness(fake: FakeHttpClient) -> Harness {
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy {
                allowed_hosts: vec!["127.0.0.1".to_string()],
                allow_private_dev: true,
            },
            Arc::new(FakeDnsResolver::new()),
        ));
        harness_with_api(fake, AuthApi::new(backend))
    }

    fn legacy_harness(fake: FakeHttpClient) -> Harness {
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy {
                allowed_hosts: vec!["127.0.0.1".to_string()],
                allow_private_dev: true,
            },
            Arc::new(FakeDnsResolver::new()),
        ));
        harness_with_api(fake, AuthApi::legacy(backend))
    }

    async fn wait_finished(
        registry: &OperationRegistry,
        op: &str,
    ) -> OperationSnapshotDomain {
        for _ in 0..400 {
            if let Some(snap) = registry.snapshot(op) {
                if snap.state != "running" {
                    return snap;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("операция {op} не завершилась");
    }

    async fn logged_in_harness() -> Harness {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/login",
            200,
            hdr(),
            vec![challenge_body(
                "",
                "authenticated",
                "login",
                Some(tokens_body("ACCESS-1", "REFRESH-1", 10_000_000, false)),
                0,
            )],
        );
        let h = harness(fake);
        let op = h
            .actor
            .login("Steve".to_string(), "password123".to_string())
            .await
            .unwrap();
        let _ = wait_finished(&h.registry, &op).await;
        h
    }

    #[tokio::test]
    async fn validation_boundaries() {
        let fake = FakeHttpClient::new();
        let h = harness(fake.clone());
        for (username, password) in [
            ("ab", "password123"),
            ("abcdefghijklmnopqrstu", "password123"),
            ("bad name", "password123"),
            ("Steve_1", "short"),
        ] {
            assert!(h.actor.login(username.to_string(), password.to_string()).await.is_err());
        }
        let err = h
            .actor
            .login("Steve_1".to_string(), "a".repeat(513))
            .await
            .unwrap_err();
        assert_eq!(err.code, "auth.invalid_password");
        assert!(fake.requests().is_empty());

        // Границы валидны: ник 3 и 16 символов, пароль 6 и 512 байт (в т.ч. UTF-8).
        for (username, password) in [
            ("ab3", "123456"),
            ("abcdefghijklmnop", &"a".repeat(512)),
            ("Steve_1", &"é".repeat(256)),
        ] {
            let fake = FakeHttpClient::new();
            fake.add_route(
                "POST",
                "http://127.0.0.1:8080/auth/login",
                200,
                hdr(),
                vec![challenge_body(
                    "",
                    "authenticated",
                    "login",
                    Some(tokens_body("ACCESS-1", "REFRESH-1", 10_000_000, false)),
                    0,
                )],
            );
            let h = harness(fake);
            let op = h
                .actor
                .login(username.to_string(), password.to_string())
                .await
                .unwrap();
            let snap = wait_finished(&h.registry, &op).await;
            assert_eq!(snap.state, "succeeded", "user={username} pwlen={}", password.len());
        }
    }

    #[tokio::test]
    async fn login_stores_scoped_keys_and_profile_cache() {
        let h = logged_in_harness().await;
        let current = h.secret.get("session:current").await.unwrap().unwrap();
        assert!(current.contains("\"profile_id\":\"u1\""));
        assert!(current.contains("\"generation\":1"));
        assert_eq!(
            h.secret.get("session:u1:refresh:device").await.unwrap(),
            Some("REFRESH-1".to_string())
        );
        for scope in ["launcher", "admin", "ygg"] {
            assert_eq!(
                h.secret
                    .get(&format!("session:u1:access:{scope}"))
                    .await
                    .unwrap(),
                Some("ACCESS-1".to_string())
            );
        }
        let cache = h.fs.file_bytes(&h.paths.profile_cache()).unwrap();
        let cache_text = String::from_utf8(cache).unwrap();
        assert!(cache_text.contains("\"generation\":1"));
        assert!(!cache_text.contains("ACCESS-1"), "токен не должен лежать в profile-cache");
        let profile = h.actor.get_session().await.unwrap().unwrap();
        assert_eq!(profile.generation, 1);
    }

    #[tokio::test]
    async fn banned_user_can_still_get_session() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/login",
            200,
            hdr(),
            vec![challenge_body(
                "",
                "authenticated",
                "login",
                Some(tokens_body("ACCESS-1", "REFRESH-1", 10_000_000, true)),
                0,
            )],
        );
        let h = harness(fake);
        let op = h
            .actor
            .login("Steve".to_string(), "password123".to_string())
            .await
            .unwrap();
        let _ = wait_finished(&h.registry, &op).await;
        let profile = h.actor.get_session().await.unwrap().expect("сессия есть");
        assert!(profile.banned, "бан в профиле виден, но не блокирует GetSession");
    }

    #[tokio::test]
    async fn passwordless_awaiting_then_authenticated() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/passwordless",
            200,
            hdr(),
            vec![challenge_body("pw-1", "awaiting_telegram", "passwordless", None, 1_060_000)],
        );
        fake.add_route_sequence(
            "GET",
            "http://127.0.0.1:8080/auth/challenge/",
            vec![
                (200, hdr(), vec![challenge_body("pw-1", "pending", "passwordless", None, 1_060_000)]),
                (200, hdr(), vec![challenge_body("pw-1", "approved", "passwordless", Some(tokens_body("ACCESS-PW", "REFRESH-PW", 10_000_000, false)), 1_060_000)]),
            ],
        );
        let h = harness(fake);
        let op = h.actor.start_passwordless("Steve".to_string()).await.unwrap();
        let _ = wait_finished(&h.registry, &op).await;
        let mut rx = h.registry.subscribe(&op, 0).unwrap();
        let mut phases = Vec::new();
        while let Ok(snap) = rx.try_recv() {
            phases.push(snap.phase);
        }
        assert!(phases.iter().any(|p| p == "auth.awaiting_telegram"), "phases={phases:?}");
        assert_eq!(phases.last().map(|p| p.as_str()), Some("auth.authenticated"));
        assert!(h.actor.get_session().await.unwrap().is_some());
    }

    #[tokio::test]
    async fn reset_confirm_purpose_mismatch_then_happy_path() {
        // Логин-challenge нельзя подтвердить как reset.
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/login",
            200,
            hdr(),
            vec![challenge_body("chal-login", "awaiting_telegram", "login_2fa", None, 10_000_000_000)],
        );
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/auth/challenge/",
            200,
            hdr(),
            vec![challenge_body("chal-login", "pending", "login_2fa", None, 10_000_000_000)],
        );
        let h = harness(fake.clone());
        let op = h
            .actor
            .login("Steve".to_string(), "password123".to_string())
            .await
            .unwrap();
        for _ in 0..200 {
            if h.registry.snapshot(&op).map(|s| s.phase) == Some("auth.awaiting_telegram".to_string()) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let err = h
            .actor
            .confirm_password_reset(
                "Steve".to_string(),
                "chal-login".to_string(),
                "123456".to_string(),
                "newpassword".to_string(),
            )
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Conflict);
        assert_eq!(err.code, "auth.purpose_mismatch");
        assert!(
            !fake.requests().iter().any(|r| r.url.contains("reset/confirm")),
            "confirm не должен уходить в сеть при чужом purpose"
        );
        h.actor.cancel_operation(&op).await.unwrap();
        let _ = wait_finished(&h.registry, &op).await;

        // Счастливый reset: approve кнопкой -> confirm с кодом.
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/reset/request",
            200,
            hdr(),
            vec![challenge_body("reset-1", "awaiting_telegram", "password_reset", None, 1_060_000)],
        );
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/auth/challenge/reset-1",
            200,
            hdr(),
            vec![challenge_body("reset-1", "approved", "password_reset", None, 1_060_000)],
        );
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/reset/confirm",
            204,
            vec![],
            vec![],
        );
        let h = harness(fake.clone());
        let op = h.actor.start_password_reset("Steve".to_string()).await.unwrap();
        let snap = wait_finished(&h.registry, &op).await;
        assert_eq!(snap.state, "succeeded");
        h.actor
            .confirm_password_reset(
                "Steve".to_string(),
                "reset-1".to_string(),
                "123456".to_string(),
                "newpassword".to_string(),
            )
            .await
            .unwrap();
        assert!(fake.requests().iter().any(|r| r.url.contains("reset/confirm")));
    }

    #[tokio::test]
    async fn token_absent_from_all_responses_and_logs() {
        let h = logged_in_harness().await;
        let profile = h.actor.get_session().await.unwrap().unwrap();
        let mut corpus = format!("{profile:?}\n");
        let filter = LogFilter::default().compile().unwrap();
        for record in h.hub.snapshot(&filter, 0) {
            corpus.push_str(&record.message);
            corpus.push('\n');
        }
        let cache = h.fs.file_bytes(&h.paths.profile_cache()).unwrap();
        corpus.push_str(&String::from_utf8_lossy(&cache));
        for secret in ["ACCESS-1", "REFRESH-1"] {
            assert!(!corpus.contains(secret), "секрет {secret} утёк в выходы: {corpus:?}");
        }
    }

    #[tokio::test]
    async fn token_profile_generation_mismatch_is_corrupt_state() {
        let h = logged_in_harness().await;
        let cache_path = h.paths.profile_cache();
        let mut value: serde_json::Value =
            serde_json::from_slice(&h.fs.file_bytes(&cache_path).unwrap()).unwrap();
        value["generation"] = serde_json::json!(999);
        h.fs.seed_file(&cache_path, serde_json::to_vec(&value).unwrap());

        let err = h.actor.get_session().await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::CorruptState);
        assert_eq!(err.code, "auth.session_desync");
        let filter = LogFilter::default().compile().unwrap();
        assert!(
            h.hub
                .snapshot(&filter, 0)
                .iter()
                .any(|r| r.message.contains("session_desync")),
            "desync обязан логироваться"
        );
    }

    #[tokio::test]
    async fn refresh_rotation_then_rejected_old_refresh_clears_session() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/login",
            200,
            hdr(),
            vec![challenge_body("", "authenticated", "login", Some(tokens_body("ACCESS-OLD", "REFRESH-OLD", 2_000, false)), 0)],
        );
        fake.add_route_sequence(
            "POST",
            "http://127.0.0.1:8080/auth/refresh",
            vec![
                (200, hdr(), vec![tokens_body("ACCESS-NEW", "REFRESH-NEW", 3_000, false)]),
                (401, hdr(), vec![b"unauthorized".to_vec()]),
            ],
        );
        let h = harness(fake.clone());
        let op = h
            .actor
            .login("Steve".to_string(), "password123".to_string())
            .await
            .unwrap();
        let _ = wait_finished(&h.registry, &op).await;

        h.clock.advance_ms(5_000); // 6000 > 2000: access истёк
        assert_eq!(
            h.actor.access_token("launcher").await.unwrap(),
            Some("ACCESS-NEW".to_string())
        );
        let all_requests = fake.requests();
        let refresh_reqs: Vec<_> = all_requests
            .iter()
            .filter(|r| r.url.ends_with("/auth/refresh"))
            .collect();
        assert_eq!(refresh_reqs.len(), 1);
        assert!(
            String::from_utf8_lossy(&refresh_reqs[0].body).contains("REFRESH-OLD"),
            "refresh обязан предъявить старый refresh"
        );
        assert_eq!(
            h.secret.get("session:u1:refresh:device").await.unwrap(),
            Some("REFRESH-NEW".to_string())
        );

        h.clock.advance_ms(5_000); // 11000 > 3000: второй refresh отклонён (401)
        assert_eq!(h.actor.access_token("launcher").await.unwrap(), None);
        assert!(h.actor.get_session().await.unwrap().is_none());
        assert_eq!(h.secret.get("session:current").await.unwrap(), None);
        assert!(!h.fs.exists(&h.paths.profile_cache()).await);
    }

    #[tokio::test]
    async fn logout_clears_locally_even_when_server_revoke_fails() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/login",
            200,
            hdr(),
            vec![challenge_body("", "authenticated", "login", Some(tokens_body("ACCESS-1", "REFRESH-1", 10_000_000, false)), 0)],
        );
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/auth/logout",
            500,
            hdr(),
            vec![b"boom".to_vec()],
        );
        let h = harness(fake.clone());
        let op = h
            .actor
            .login("Steve".to_string(), "password123".to_string())
            .await
            .unwrap();
        let _ = wait_finished(&h.registry, &op).await;
        assert!(h.actor.get_session().await.unwrap().is_some());

        h.actor.logout().await.unwrap();
        assert!(fake.requests().iter().any(|r| r.url.contains("/auth/logout")));
        assert!(h.actor.get_session().await.unwrap().is_none());
        assert_eq!(h.secret.get("session:u1:refresh:device").await.unwrap(), None);
        assert_eq!(h.secret.get("session:current").await.unwrap(), None);
    }

    #[tokio::test]
    async fn legacy_login_passwordless_and_refresh_revalidate() {
        // Legacy login: один токен во все scopes, refresh — перевалидация.
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/api/login",
            200,
            hdr(),
            vec![br#"{"status":"ok","profile":{"id":"u9","name":"LegacySteve","ban":null},"token":"LEGACY-TOK"}"#.to_vec()],
        );
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/api/session",
            200,
            hdr(),
            vec![br#"{"profile":{"id":"u9","name":"LegacySteve","ban":null}}"#.to_vec()],
        );
        let h = legacy_harness(fake);
        let op = h
            .actor
            .login("LegacySteve".to_string(), "password123".to_string())
            .await
            .unwrap();
        let snap = wait_finished(&h.registry, &op).await;
        assert_eq!(snap.state, "succeeded");
        assert_eq!(
            h.actor.access_token("launcher").await.unwrap(),
            Some("LEGACY-TOK".to_string())
        );
        assert_eq!(
            h.actor.access_token("ygg").await.unwrap(),
            Some("LEGACY-TOK".to_string()),
            "legacy-токен кладётся во все scopes совместимости"
        );
        let profile = h.actor.get_session().await.unwrap().unwrap();
        assert_eq!(profile.username, "LegacySteve");

        // Legacy passwordless: маршрут опроса выбирается по purpose.
        // Status-маршрут регистрируем первым: FakeHttpClient матчит по префиксу.
        let fake = FakeHttpClient::new();
        fake.add_route_sequence(
            "POST",
            "http://127.0.0.1:8080/api/login/passwordless/status",
            vec![
                (200, hdr(), vec![br#"{"status":"pending"}"#.to_vec()]),
                (200, hdr(), vec![br#"{"status":"approved","auth":{"profile":{"id":"u9","name":"LegacySteve","ban":null},"token":"LEGACY-TOK"}}"#.to_vec()]),
            ],
        );
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/api/login/passwordless",
            200,
            hdr(),
            vec![br#"{"status":"two_factor_required","challenge":"leg-1","buttonApproval":true}"#.to_vec()],
        );
        let h = legacy_harness(fake);
        let op = h.actor.start_passwordless("LegacySteve".to_string()).await.unwrap();
        let snap = wait_finished(&h.registry, &op).await;
        assert_eq!(snap.state, "succeeded");
        assert!(h.actor.get_session().await.unwrap().is_some());
    }
}
