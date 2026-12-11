//! Публичная статистика сервера с сайта (`/admin/public/*`): рейтинги и
//! головы игроков. Только allowlisted-хост сайта, с кэшем в памяти.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::backend::BackendClient;
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::http::{collect_limited, HttpRequest};

pub const DEFAULT_SITE_URL: &str = "https://stardust-mc.xyz";
const BOARDS_TTL: Duration = Duration::from_secs(60);
const AVATAR_TTL: Duration = Duration::from_secs(600);
const MAX_BOARDS_BYTES: u64 = 256 * 1024;
const MAX_AVATAR_BYTES: u64 = 64 * 1024;
const MAX_AVATARS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Entry {
    pub rank: u32,
    pub username: String,
    pub value: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Leaderboards {
    /// Секунды.
    pub playtime: Vec<Entry>,
    pub deaths: Vec<Entry>,
    pub blocks_mined: Vec<Entry>,
    /// Сантиметры (как в статистике Minecraft).
    pub distance: Vec<Entry>,
}

/// Клиент и адрес публичного статуса сервера (`STARDUST_SITE_URL`).
pub fn public_status_endpoint(backend: &Arc<BackendClient>) -> (Arc<BackendClient>, String) {
    let site = std::env::var("STARDUST_SITE_URL").unwrap_or_else(|_| DEFAULT_SITE_URL.into());
    let host = url::Url::parse(&site)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string));
    let url = format!("{}/admin/public/server-status", site.trim_end_matches('/'));
    (backend.with_extra_hosts(&host.into_iter().collect::<Vec<_>>()), url)
}

pub struct SiteStats {
    backend: Arc<BackendClient>,
    base_url: String,
    boards: Mutex<Option<(Instant, Leaderboards)>>,
    avatars: Mutex<HashMap<String, (Instant, Vec<u8>)>>,
}

impl SiteStats {
    pub fn new(backend: Arc<BackendClient>, base_url: String) -> Self {
        let host = url::Url::parse(&base_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string));
        Self {
            backend: backend.with_extra_hosts(&host.into_iter().collect::<Vec<_>>()),
            base_url: base_url.trim_end_matches('/').to_string(),
            boards: Mutex::new(None),
            avatars: Mutex::new(HashMap::new()),
        }
    }

    /// `STARDUST_SITE_URL` или публичный сайт.
    pub fn from_env(backend: Arc<BackendClient>) -> Self {
        let url = std::env::var("STARDUST_SITE_URL").unwrap_or_else(|_| DEFAULT_SITE_URL.into());
        Self::new(backend, url)
    }

    async fn get(&self, path: &str, max: u64) -> Result<Vec<u8>> {
        let response = self
            .backend
            .execute(HttpRequest {
                method: "GET".to_string(),
                url: format!("{}/admin/public/{path}", self.base_url),
                headers: vec![],
                body: None,
            })
            .await?;
        if !(200..300).contains(&response.status) {
            return Err(crate::backend::classify_http_status(response.status, &response.headers));
        }
        collect_limited(response, max).await
    }

    /// Рейтинги и признак «устарело» (сайт не ответил, отдан кэш).
    pub async fn leaderboards(&self) -> Result<(Leaderboards, bool)> {
        let cached = self.boards.lock().expect("stats mutex").clone();
        if let Some((at, boards)) = &cached {
            if at.elapsed() < BOARDS_TTL {
                return Ok((boards.clone(), false));
            }
        }
        let fetched = match self.get("leaderboards", MAX_BOARDS_BYTES).await {
            Ok(bytes) => serde_json::from_slice::<Leaderboards>(&bytes).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "stats.bad_response", false)
            }),
            Err(err) => Err(err),
        };
        match (fetched, cached) {
            (Ok(boards), _) => {
                *self.boards.lock().expect("stats mutex") = Some((Instant::now(), boards.clone()));
                Ok((boards, false))
            }
            (Err(_), Some((_, boards))) => Ok((boards, true)),
            (Err(err), None) => Err(err),
        }
    }

    /// PNG головы игрока.
    pub async fn avatar(&self, username: &str) -> Result<Vec<u8>> {
        let valid = (1..=16).contains(&username.len())
            && username.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !valid {
            return Err(DomainError::new(ErrorKind::InvalidInput, "stats.invalid_username", false));
        }
        if let Some((at, png)) = self.avatars.lock().expect("stats mutex").get(username) {
            if at.elapsed() < AVATAR_TTL {
                return Ok(png.clone());
            }
        }
        let png = self.get(&format!("avatars/{username}"), MAX_AVATAR_BYTES).await?;
        if !png.starts_with(b"\x89PNG") {
            return Err(DomainError::new(ErrorKind::IntegrityMismatch, "stats.bad_response", false));
        }
        let mut avatars = self.avatars.lock().expect("stats mutex");
        if avatars.len() >= MAX_AVATARS {
            avatars.clear();
        }
        avatars.insert(username.to_string(), (Instant::now(), png.clone()));
        Ok(png)
    }
}

#[cfg(test)]
mod tests;
