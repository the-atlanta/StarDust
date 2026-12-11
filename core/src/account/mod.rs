//! Вкладка «Аккаунт»: эндпоинты auth-сервера (`/api/account`,
//! `/api/me`, `/api/skin`, `/api/coins`, `/api/stats`) с токеном сессии.
//! Токен берётся у актора сессии и наружу не выходит.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::session::SessionActor;
use crate::backend::{classify_http_status, BackendClient};
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::http::{collect_limited, HttpRequest};

#[cfg(test)]
mod tests;

const MAX_BYTES: u64 = 256 * 1024;
/// Монеты скрыты по решению владельца сервера; `true` вернёт строку в профиле.
const SHOW_COINS: bool = false;
pub const MAX_SKIN_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Badge {
    pub id: i32,
    pub emoji: String,
    pub label: String,
    #[serde(default)]
    pub color: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gradient {
    pub id: i32,
    pub label: String,
    pub color_start: String,
    pub color_end: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Customization {
    pub available_badges: Vec<Badge>,
    pub available_gradients: Vec<Gradient>,
    pub active_badge_id: Option<i32>,
    pub active_gradient_id: Option<i32>,
}

#[derive(Debug, Clone, Default)]
pub struct Overview {
    pub username: String,
    pub uuid: String,
    pub is_admin: bool,
    pub telegram_linked: bool,
    pub ban_reason: Option<String>,
    pub style: Customization,
    pub coins: Option<i64>,
    pub playtime_secs: Option<i64>,
    /// RFC 3339 из /api/stats (`lastJoinedAt`); None — не заходил/не отдаёт.
    pub last_joined_at: Option<String>,
}

#[derive(Clone)]
pub struct AccountApi {
    backend: Arc<BackendClient>,
    session: SessionActor,
    base_url: String,
}

impl AccountApi {
    pub fn new(backend: Arc<BackendClient>, session: SessionActor, base_url: String) -> Self {
        let host = url::Url::parse(&base_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string));
        Self {
            backend: backend.with_extra_hosts(&host.into_iter().collect::<Vec<_>>()),
            session,
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    pub fn session(&self) -> &SessionActor {
        &self.session
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Vec<u8>> {
        let token = self.session.account_token().await?;
        let mut headers = vec![("authorization".to_string(), format!("Bearer {token}"))];
        let body = body.map(|value| {
            headers.push(("content-type".to_string(), "application/json".to_string()));
            let bytes = bytes::Bytes::from(value.to_string().into_bytes());
            Box::pin(futures_util::stream::once(async move { Ok(bytes) })) as _
        });
        let response = self
            .backend
            .execute(HttpRequest {
                method: method.to_string(),
                url: format!("{}{path}", self.base_url),
                headers,
                body,
            })
            .await?;
        let (status, headers) = (response.status, response.headers.clone());
        let bytes = collect_limited(response, MAX_BYTES).await?;
        if (200..300).contains(&status) {
            Ok(bytes)
        } else {
            Err(classify_http_status(status, &headers))
        }
    }

    async fn get_json(&self, path: &str) -> Result<Value> {
        let bytes = self.call("GET", path, None).await?;
        serde_json::from_slice(&bytes).map_err(|_| bad_response())
    }

    /// Профиль обязателен; кастомизация, монеты и статистика - по наличию.
    pub async fn overview(&self) -> Result<Overview> {
        let account = self.get_json("/api/account").await?;
        let profile = &account["profile"];
        let text = |v: &Value| v.as_str().map(str::to_string);
        let style = self
            .get_json("/api/me/customization")
            .await
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        let coins = match SHOW_COINS {
            true => self.get_json("/api/coins").await.ok().and_then(|v| v["balance"].as_i64()),
            false => None,
        };
        let stats = self.get_json("/api/stats").await.ok();
        let playtime = stats.as_ref().and_then(|v| v["playtimeSeconds"].as_i64());
        let last_joined_at = stats.as_ref().and_then(last_joined_at_of);
        Ok(Overview {
            username: text(&profile["name"]).or_else(|| text(&profile["username"])).ok_or_else(bad_response)?,
            uuid: text(&profile["uuid"]).or_else(|| text(&profile["id"])).ok_or_else(bad_response)?,
            is_admin: account["isAdmin"].as_bool().unwrap_or(false),
            telegram_linked: account["telegramLinked"].as_bool().unwrap_or(false),
            ban_reason: account["ban"].is_object().then(|| text(&account["ban"]["reason"]).unwrap_or_default()),
            style,
            coins,
            playtime_secs: playtime,
            last_joined_at,
        })
    }

    pub async fn set_style(&self, badge_id: Option<i32>, gradient_id: Option<i32>) -> Result<()> {
        let body = json!({ "badge_id": badge_id, "gradient_id": gradient_id });
        self.call("PUT", "/api/me/active", Some(body)).await.map(drop)
    }

    pub async fn change_username(&self, new_name: &str) -> Result<()> {
        let name = new_name.trim();
        let valid = (3..=16).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !valid {
            return Err(invalid("account.invalid_username"));
        }
        self.call("POST", "/api/account/username", Some(json!({ "newUsername": name })))
            .await
            .map_err(|e| match e.code {
                "http.status_4xx" => DomainError::new(ErrorKind::Conflict, "account.name_taken", false),
                _ => e,
            })?;
        self.session.rename_cached(name).await
    }

    pub async fn change_password(&self, current: &str, new: &str) -> Result<()> {
        let body = json!({ "currentPassword": current, "newPassword": new });
        self.confirmed("/api/account/password", body).await
    }

    pub async fn unlink_telegram(&self, password: &str) -> Result<()> {
        self.confirmed("/api/account/telegram/unlink", json!({ "password": password })).await
    }

    pub async fn delete_account(&self, password: &str) -> Result<()> {
        self.confirmed("/api/account/delete", json!({ "password": password })).await?;
        self.session.logout().await
    }

    /// Запрос, подтверждаемый паролем: 401/403 здесь - неверный пароль.
    async fn confirmed(&self, path: &str, body: Value) -> Result<()> {
        self.call("POST", path, Some(body)).await.map(drop).map_err(|e| match e.kind {
            ErrorKind::Unauthorized | ErrorKind::PermissionDenied => invalid("account.bad_password"),
            _ => e,
        })
    }

    pub async fn upload_skin(&self, png: &[u8], slim: bool) -> Result<()> {
        let size = crate::assets::png::png_dimensions(png);
        if png.len() > MAX_SKIN_BYTES || !matches!(size, Some((64, 64) | (64, 32))) {
            return Err(invalid("account.bad_skin"));
        }
        let uuid = self.uuid().await?;
        let body = json!({
            "uuid": uuid,
            "pngBase64": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png),
            "model": if slim { "slim" } else { "classic" },
        });
        self.call("POST", "/api/skin/upload", Some(body)).await.map(drop)
    }

    pub async fn import_skin(&self, source: &str, keep_synced: bool) -> Result<()> {
        let source = source.trim();
        if source.is_empty() || source.len() > 36 {
            return Err(invalid("account.bad_source"));
        }
        let body = json!({ "uuid": self.uuid().await?, "source": source, "keep_synced": keep_synced });
        self.call("POST", "/api/skin/import", Some(body)).await.map(drop)
    }

    async fn uuid(&self) -> Result<String> {
        let session = self.session.get_session().await?;
        session
            .map(|p| p.profile_id)
            .ok_or_else(|| DomainError::new(ErrorKind::Unauthorized, "auth.no_session", false))
    }
}

/// `lastJoinedAt` из /api/stats: пустая строка = не заходил (None).
fn last_joined_at_of(stats: &Value) -> Option<String> {
    stats["lastJoinedAt"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn invalid(code: &'static str) -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, code, false)
}

fn bad_response() -> DomainError {
    DomainError::new(ErrorKind::IntegrityMismatch, "account.bad_response", false)
}
