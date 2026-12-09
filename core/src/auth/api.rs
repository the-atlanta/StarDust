//! Порт `ServerApi` и его адаптеры (решение владельца №16, design §13).
//!
//! Два режима целиком под портом, proto-контракт ядра от режима не зависит:
//! - `LegacyServerApi` — существующий Admin/auth API (`/api/...`): первый
//!   рабочий путь на реальной игре, пока нет доступа к новому API (Рома).
//!   Legacy-токен один и без scopes: кладётся во все scopes совместимости,
//!   refresh-эндпоинта нет — `refresh` перевалидирует токен через
//!   `GET /api/session` и возвращает тот же токен.
//! - `NewServerApi` — новое серверное API (`/auth/...`, scoped-токены,
//!   refresh-ротация). Включается конфигурацией, когда доступ выдан.
//!
//! `AuthApi` — фасад из плана Task 2 (`AuthApi::new(backend)` = New-адаптер),
//! `SessionActor` зависит от фасада и не знает о режиме.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::backend::BackendClient;
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::http::HttpRequest;

pub const PURPOSE_LOGIN_2FA: &str = "login_2fa";
pub const PURPOSE_PASSWORDLESS: &str = "passwordless";
pub const PURPOSE_PASSWORD_RESET: &str = "password_reset";

pub const ALL_SCOPES: [&str; 3] = ["launcher", "admin", "ygg"];

/// Дефолтная база нового API (dev): `config.server_url` по плану.
pub const DEFAULT_SERVER_BASE_URL: &str = "http://127.0.0.1:8080";

const MAX_JSON_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileDto {
    pub profile_id: String,
    pub username: String,
    pub banned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenBundle {
    pub access: BTreeMap<String, String>,
    pub refresh_token: String,
    pub access_expires_at_ms: BTreeMap<String, i64>,
    pub profile: ProfileDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeDto {
    pub challenge_id: String,
    pub purpose: String,
    pub status: String,
    pub expires_at_ms: i64,
    pub tokens: Option<TokenBundle>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmResetDto {
    pub challenge_id: String,
    pub username: String,
    pub code: String,
    pub new_password: String,
}

#[async_trait]
pub trait ServerApi: Send + Sync {
    async fn login(&self, username: &str, password: &str, device_id: &str) -> Result<ChallengeDto>;
    async fn register(&self, username: &str, password: &str, device_id: &str) -> Result<ChallengeDto>;
    async fn start_passwordless(&self, username: &str, device_id: &str) -> Result<ChallengeDto>;
    async fn start_password_reset(&self, username: &str, device_id: &str) -> Result<ChallengeDto>;
    async fn confirm_password_reset(&self, req: &ConfirmResetDto) -> Result<()>;
    async fn challenge(&self, challenge_id: &str) -> Result<ChallengeDto>;
    async fn refresh(&self, refresh_token: &str, device_id: &str) -> Result<TokenBundle>;
    async fn logout(&self, access_token: &str) -> Result<()>;
    async fn me(&self, access_token: &str) -> Result<ProfileDto>;
}

fn join_url(base: &str, path: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), path.trim_start_matches('/'))
}

fn path_escape(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn json_request(method: &str, url: String, body: serde_json::Value) -> HttpRequest {
    let bytes = bytes::Bytes::from(
        serde_json::to_vec(&body).expect("тело запроса сериализуется всегда"),
    );
    HttpRequest {
        method: method.to_string(),
        url,
        headers: vec![("content-type".to_string(), "application/json".to_string())],
        body: Some(Box::pin(futures_util::stream::once(async move { Ok(bytes) }))),
    }
}

fn bearer_request(method: &str, url: String, access_token: &str) -> HttpRequest {
    HttpRequest {
        method: method.to_string(),
        url,
        headers: vec![(
            "authorization".to_string(),
            format!("Bearer {access_token}"),
        )],
        body: None,
    }
}

async fn execute_status_only(backend: &BackendClient, req: HttpRequest) -> Result<()> {
    let resp = backend.execute(req).await?;
    let status = resp.status;
    let headers = resp.headers.clone();
    let _ = crate::ports::http::collect_limited(resp, MAX_JSON_BYTES).await?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(crate::backend::classify_http_status(status, &headers))
    }
}

fn bad_response() -> DomainError {
    DomainError::new(ErrorKind::IntegrityMismatch, "auth.bad_response", false)
}

// ---------- NewServerApi (целевое API /auth/*) ----------

pub struct NewServerApi {
    backend: Arc<BackendClient>,
    base_url: String,
}

impl NewServerApi {
    pub fn new(backend: Arc<BackendClient>) -> Self {
        Self::with_base_url(backend, DEFAULT_SERVER_BASE_URL.to_string())
    }

    pub fn with_base_url(backend: Arc<BackendClient>, base_url: String) -> Self {
        Self { backend, base_url }
    }

    async fn post_challenge(&self, path: &str, body: serde_json::Value) -> Result<ChallengeDto> {
        self.backend
            .execute_json(json_request("POST", join_url(&self.base_url, path), body), MAX_JSON_BYTES)
            .await
    }
}

#[async_trait]
impl ServerApi for NewServerApi {
    async fn login(&self, username: &str, password: &str, device_id: &str) -> Result<ChallengeDto> {
        self.post_challenge(
            "/auth/login",
            serde_json::json!({"username": username, "password": password, "device_id": device_id}),
        )
        .await
    }

    async fn register(&self, username: &str, password: &str, device_id: &str) -> Result<ChallengeDto> {
        self.post_challenge(
            "/auth/register",
            serde_json::json!({"username": username, "password": password, "device_id": device_id}),
        )
        .await
    }

    async fn start_passwordless(&self, username: &str, device_id: &str) -> Result<ChallengeDto> {
        self.post_challenge(
            "/auth/passwordless",
            serde_json::json!({"username": username, "device_id": device_id}),
        )
        .await
    }

    async fn start_password_reset(&self, username: &str, device_id: &str) -> Result<ChallengeDto> {
        self.post_challenge(
            "/auth/reset/request",
            serde_json::json!({"username": username, "device_id": device_id}),
        )
        .await
    }

    async fn confirm_password_reset(&self, req: &ConfirmResetDto) -> Result<()> {
        execute_status_only(
            &self.backend,
            json_request(
                "POST",
                join_url(&self.base_url, "/auth/reset/confirm"),
                serde_json::json!({
                    "challenge_id": req.challenge_id,
                    "username": req.username,
                    "code": req.code,
                    "new_password": req.new_password,
                }),
            ),
        )
        .await
    }

    async fn challenge(&self, challenge_id: &str) -> Result<ChallengeDto> {
        let url = join_url(
            &self.base_url,
            &format!("/auth/challenge/{}", path_escape(challenge_id)),
        );
        self.backend
            .execute_json(
                HttpRequest {
                    method: "GET".to_string(),
                    url,
                    headers: vec![],
                    body: None,
                },
                MAX_JSON_BYTES,
            )
            .await
    }

    async fn refresh(&self, refresh_token: &str, device_id: &str) -> Result<TokenBundle> {
        self.backend
            .execute_json(
                json_request(
                    "POST",
                    join_url(&self.base_url, "/auth/refresh"),
                    serde_json::json!({"refresh_token": refresh_token, "device_id": device_id}),
                ),
                MAX_JSON_BYTES,
            )
            .await
    }

    async fn logout(&self, access_token: &str) -> Result<()> {
        execute_status_only(
            &self.backend,
            bearer_request("POST", join_url(&self.base_url, "/auth/logout"), access_token),
        )
        .await
    }

    async fn me(&self, access_token: &str) -> Result<ProfileDto> {
        self.backend
            .execute_json(
                bearer_request("GET", join_url(&self.base_url, "/auth/me"), access_token),
                MAX_JSON_BYTES,
            )
            .await
    }
}

// ---------- LegacyServerApi (существующий auth/Admin API /api/*) ----------

pub struct LegacyServerApi {
    backend: Arc<BackendClient>,
    base_url: String,
    /// challenge_id → purpose: legacy-статусы не несут purpose, а маршрут
    /// опроса зависит от сценария (login_2fa/passwordless/password_reset).
    purposes: Mutex<HashMap<String, String>>,
}

impl LegacyServerApi {
    pub fn new(backend: Arc<BackendClient>) -> Self {
        Self::with_base_url(backend, DEFAULT_SERVER_BASE_URL.to_string())
    }

    pub fn with_base_url(backend: Arc<BackendClient>, base_url: String) -> Self {
        Self {
            backend,
            base_url,
            purposes: Mutex::new(HashMap::new()),
        }
    }

    fn remember_purpose(&self, challenge_id: &str, purpose: &str) {
        if !challenge_id.is_empty() {
            self.purposes
                .lock()
                .expect("LegacyServerApi mutex отравлен")
                .insert(challenge_id.to_string(), purpose.to_string());
        }
    }

    fn legacy_profile(value: &serde_json::Value) -> Result<ProfileDto> {
        let profile_id = value
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(bad_response)?
            .to_string();
        let username = value
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or_else(bad_response)?
            .to_string();
        let banned = matches!(value.get("ban"), Some(v) if !v.is_null());
        Ok(ProfileDto {
            profile_id,
            username,
            banned,
        })
    }

    fn legacy_bundle(profile: ProfileDto, token: String) -> TokenBundle {
        // Legacy-токен один, без scopes и без expiry: помечается во все
        // scopes совместимости, expiry=0 — «неизвестен, не протухает локально».
        let mut access = BTreeMap::new();
        let mut expires = BTreeMap::new();
        for scope in ALL_SCOPES {
            access.insert(scope.to_string(), token.clone());
            expires.insert(scope.to_string(), 0);
        }
        TokenBundle {
            access,
            refresh_token: token,
            access_expires_at_ms: expires,
            profile,
        }
    }

    fn parse_auth_response(&self, value: &serde_json::Value) -> Result<TokenBundle> {
        let token = value
            .get("token")
            .and_then(|v| v.as_str())
            .ok_or_else(bad_response)?
            .to_string();
        let profile = Self::legacy_profile(value.get("profile").ok_or_else(bad_response)?)?;
        Ok(Self::legacy_bundle(profile, token))
    }

    fn parse_login_result(
        &self,
        value: &serde_json::Value,
        purpose: &str,
    ) -> Result<ChallengeDto> {
        match value.get("status").and_then(|v| v.as_str()) {
            Some("ok") => Ok(ChallengeDto {
                challenge_id: String::new(),
                purpose: purpose.to_string(),
                status: "authenticated".to_string(),
                expires_at_ms: 0,
                tokens: Some(self.parse_auth_response(value)?),
            }),
            Some("two_factor_required") => {
                let challenge_id = value
                    .get("challenge")
                    .and_then(|v| v.as_str())
                    .ok_or_else(bad_response)?
                    .to_string();
                self.remember_purpose(&challenge_id, purpose);
                Ok(ChallengeDto {
                    challenge_id,
                    purpose: purpose.to_string(),
                    status: "awaiting_telegram".to_string(),
                    expires_at_ms: 0,
                    tokens: None,
                })
            }
            _ => Err(bad_response()),
        }
    }

    async fn post_value(&self, path: &str, body: serde_json::Value) -> Result<serde_json::Value> {
        self.backend
            .execute_json(json_request("POST", join_url(&self.base_url, path), body), MAX_JSON_BYTES)
            .await
    }
}

#[async_trait]
impl ServerApi for LegacyServerApi {
    async fn login(&self, username: &str, password: &str, _device_id: &str) -> Result<ChallengeDto> {
        let value = self
            .post_value(
                "/api/login",
                serde_json::json!({"username": username, "password": password}),
            )
            .await?;
        self.parse_login_result(&value, PURPOSE_LOGIN_2FA)
    }

    async fn register(&self, username: &str, password: &str, _device_id: &str) -> Result<ChallengeDto> {
        let value = self
            .post_value(
                "/api/register",
                serde_json::json!({"username": username, "password": password}),
            )
            .await?;
        Ok(ChallengeDto {
            challenge_id: String::new(),
            purpose: PURPOSE_LOGIN_2FA.to_string(),
            status: "authenticated".to_string(),
            expires_at_ms: 0,
            tokens: Some(self.parse_auth_response(&value)?),
        })
    }

    async fn start_passwordless(&self, username: &str, _device_id: &str) -> Result<ChallengeDto> {
        let value = self
            .post_value(
                "/api/login/passwordless",
                serde_json::json!({"username": username}),
            )
            .await?;
        self.parse_login_result(&value, PURPOSE_PASSWORDLESS)
    }

    async fn start_password_reset(&self, username: &str, _device_id: &str) -> Result<ChallengeDto> {
        let value = self
            .post_value("/api/password/reset", serde_json::json!({"username": username}))
            .await?;
        self.parse_login_result(&value, PURPOSE_PASSWORD_RESET)
    }

    async fn confirm_password_reset(&self, req: &ConfirmResetDto) -> Result<()> {
        execute_status_only(
            &self.backend,
            json_request(
                "POST",
                join_url(&self.base_url, "/api/password/reset/confirm"),
                serde_json::json!({
                    "challenge": req.challenge_id,
                    "code": req.code,
                    "newPassword": req.new_password,
                }),
            ),
        )
        .await
    }

    async fn challenge(&self, challenge_id: &str) -> Result<ChallengeDto> {
        let purpose = self
            .purposes
            .lock()
            .expect("LegacyServerApi mutex отравлен")
            .get(challenge_id)
            .cloned()
            .unwrap_or_else(|| PURPOSE_LOGIN_2FA.to_string());
        let path = match purpose.as_str() {
            PURPOSE_PASSWORDLESS => "/api/login/passwordless/status",
            PURPOSE_PASSWORD_RESET => "/api/password/reset/status",
            _ => "/api/login/2fa/status",
        };
        let value = self
            .post_value(path, serde_json::json!({"challenge": challenge_id}))
            .await?;
        let status = value
            .get("status")
            .and_then(|v| v.as_str())
            .ok_or_else(bad_response)?
            .to_string();
        let tokens = match value.get("auth") {
            Some(auth) if !auth.is_null() => Some(self.parse_auth_response(auth)?),
            _ => None,
        };
        Ok(ChallengeDto {
            challenge_id: challenge_id.to_string(),
            purpose,
            status,
            expires_at_ms: 0,
            tokens,
        })
    }

    async fn refresh(&self, refresh_token: &str, _device_id: &str) -> Result<TokenBundle> {
        // Legacy refresh-эндпоинта нет: перевалидируем токен сессией.
        let profile = self.me(refresh_token).await?;
        Ok(Self::legacy_bundle(profile, refresh_token.to_string()))
    }

    async fn logout(&self, access_token: &str) -> Result<()> {
        execute_status_only(
            &self.backend,
            bearer_request("POST", join_url(&self.base_url, "/api/logout"), access_token),
        )
        .await
    }

    async fn me(&self, access_token: &str) -> Result<ProfileDto> {
        let value: serde_json::Value = self
            .backend
            .execute_json(
                bearer_request("GET", join_url(&self.base_url, "/api/session"), access_token),
                MAX_JSON_BYTES,
            )
            .await?;
        Self::legacy_profile(value.get("profile").ok_or_else(bad_response)?)
    }
}

// ---------- AuthApi: фасад плана Task 2 ----------

pub struct AuthApi {
    inner: Arc<dyn ServerApi>,
}

impl AuthApi {
    /// Целевое API (`/auth/*`) — сигнатура плана Task 2.
    pub fn new(backend: Arc<BackendClient>) -> Self {
        Self::from_server_api(Arc::new(NewServerApi::new(backend)))
    }

    pub fn with_base_url(backend: Arc<BackendClient>, base_url: String) -> Self {
        Self::from_server_api(Arc::new(NewServerApi::with_base_url(backend, base_url)))
    }

    /// Legacy-адаптер к существующему Admin/auth API (решение №16: первым).
    pub fn legacy(backend: Arc<BackendClient>) -> Self {
        Self::from_server_api(Arc::new(LegacyServerApi::new(backend)))
    }

    pub fn legacy_with_base_url(backend: Arc<BackendClient>, base_url: String) -> Self {
        Self::from_server_api(Arc::new(LegacyServerApi::with_base_url(backend, base_url)))
    }

    pub fn from_server_api(inner: Arc<dyn ServerApi>) -> Self {
        Self { inner }
    }

    pub async fn login(&self, username: &str, password: &str, device_id: &str) -> Result<ChallengeDto> {
        self.inner.login(username, password, device_id).await
    }

    pub async fn register(&self, username: &str, password: &str, device_id: &str) -> Result<ChallengeDto> {
        self.inner.register(username, password, device_id).await
    }

    pub async fn start_passwordless(&self, username: &str, device_id: &str) -> Result<ChallengeDto> {
        self.inner.start_passwordless(username, device_id).await
    }

    pub async fn start_password_reset(&self, username: &str, device_id: &str) -> Result<ChallengeDto> {
        self.inner.start_password_reset(username, device_id).await
    }

    pub async fn confirm_password_reset(&self, req: &ConfirmResetDto) -> Result<()> {
        self.inner.confirm_password_reset(req).await
    }

    pub async fn challenge(&self, challenge_id: &str) -> Result<ChallengeDto> {
        self.inner.challenge(challenge_id).await
    }

    pub async fn refresh(&self, refresh_token: &str, device_id: &str) -> Result<TokenBundle> {
        self.inner.refresh(refresh_token, device_id).await
    }

    pub async fn logout(&self, access_token: &str) -> Result<()> {
        self.inner.logout(access_token).await
    }

    pub async fn me(&self, access_token: &str) -> Result<ProfileDto> {
        self.inner.me(access_token).await
    }
}
