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
    /// Подсказка бэкенда для UI («Подтвердите вход в Telegram») — для
    /// passwordless/2FA ожидания; пробрасывается в operation snapshot.
    #[serde(default)]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmResetDto {
    pub challenge_id: String,
    pub username: String,
    pub code: String,
    pub new_password: String,
}

/// Одноразовый код привязки Telegram (`/start <code>` боту).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelegramLinkDto {
    pub code: String,
    pub bot_username: Option<String>,
    pub deep_link: Option<String>,
}

fn unsupported() -> DomainError {
    DomainError::new(ErrorKind::Unspecified, "auth.backend_not_implemented", false)
}

#[async_trait]
pub trait ServerApi: Send + Sync {
    /// 2FA: обмен кода из Telegram на сессию.
    async fn submit_code(&self, _challenge_id: &str, _code: &str) -> Result<TokenBundle> {
        Err(unsupported())
    }
    async fn telegram_link_start(&self, _access_token: &str) -> Result<TelegramLinkDto> {
        Err(unsupported())
    }
    async fn telegram_linked(&self, _access_token: &str) -> Result<bool> {
        Err(unsupported())
    }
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


mod legacy_api;
mod new_api;

pub use legacy_api::LegacyServerApi;
pub use new_api::NewServerApi;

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

    pub async fn submit_code(&self, challenge_id: &str, code: &str) -> Result<TokenBundle> {
        self.inner.submit_code(challenge_id, code).await
    }

    pub async fn telegram_link_start(&self, access_token: &str) -> Result<TelegramLinkDto> {
        self.inner.telegram_link_start(access_token).await
    }

    pub async fn telegram_linked(&self, access_token: &str) -> Result<bool> {
        self.inner.telegram_linked(access_token).await
    }

    pub async fn logout(&self, access_token: &str) -> Result<()> {
        self.inner.logout(access_token).await
    }

    pub async fn me(&self, access_token: &str) -> Result<ProfileDto> {
        self.inner.me(access_token).await
    }
}
