//! Автоперенос входа старого лаунчера в хранилище ядра.
//!
//! Старый лаунчер держит сессию в двух файлах рядом с данными:
//! `session.json` (`{"profile": {...}, "token": "..."}`) и
//! `session-token.json` (`{"token": "...", "profile_id": "..."}`).
//! Переносим токен в SecretStore ядра, профиль — в `profile-cache.json`,
//! чтобы тестер не вводил вход заново. Токен не логируется и наружу
//! не отдаётся; старые файлы не трогаем.

use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::*;

/// Отдельный перенос не должен читать гигантские файлы: старые сессии
/// весят сотни байт.
const LEGACY_MAX_BYTES: u64 = 64 * 1024;

#[derive(Debug, Deserialize)]
struct LegacySessionFile {
    profile: LegacyProfile,
    /// Реальный старый лаунчер держит токен только в session-token.json,
    /// в session.json лежит лишь профиль — поле необязательно.
    #[serde(default)]
    token: String,
}

#[derive(Debug, Deserialize)]
struct LegacyProfile {
    id: String,
    name: String,
    #[serde(default)]
    ban: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct LegacyTokenFile {
    token: String,
    #[serde(default)]
    profile_id: Option<String>,
}

impl SessionInner {
    async fn read_legacy_json<T: DeserializeOwned>(&self, path: &Path) -> Option<T> {
        match self.fs.metadata(path).await {
            Ok(Some(meta)) if meta.size > LEGACY_MAX_BYTES => return None,
            Ok(Some(_)) => {}
            _ => return None,
        }
        let bytes = self.fs.read(path).await.ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}

impl SessionActor {
    /// Один раз при старте: если своего входа ещё нет, подхватываем сессию
    /// старого лаунчера из `legacy_dir`. Возвращает `true`, если импортировали.
    /// Любая проблема со старыми файлами — честный `false`, не ошибка запуска.
    pub async fn import_legacy_session(&self, legacy_dir: &Path) -> Result<bool> {
        if self.inner.load_session().await?.is_some() {
            return Ok(false);
        }
        let session: LegacySessionFile = match self
            .inner
            .read_legacy_json(&legacy_dir.join("session.json"))
            .await
        {
            Some(parsed) => parsed,
            None => return Ok(false),
        };
        if session.profile.id.trim().is_empty() || session.profile.name.trim().is_empty() {
            return Ok(false);
        }
        let token = self
            .legacy_token(&session, &legacy_dir.join("session-token.json"))
            .await;
        let Some(token) = token else {
            return Ok(false);
        };
        let profile = ProfileDto {
            profile_id: session.profile.id.clone(),
            username: session.profile.name.clone(),
            banned: session.profile.ban.is_some(),
        };
        let mut access = BTreeMap::new();
        let mut expires = BTreeMap::new();
        for scope in ALL_SCOPES {
            access.insert(scope.to_string(), token.clone());
            expires.insert(scope.to_string(), 0);
        }
        let bundle = TokenBundle {
            access,
            refresh_token: token,
            access_expires_at_ms: expires,
            profile,
        };
        self.inner.store_tokens(&bundle).await?;
        self.inner.log(
            LogLevelDomain::Info,
            format!(
                "auth: legacy session imported profile={} (token скрыт)",
                session.profile.id
            ),
        );
        Ok(true)
    }

    /// Токен старого формата: `session-token.json` главнее, но только если
    /// он принадлежит тому же профилю; иначе берём токен из `session.json`.
    async fn legacy_token(&self, session: &LegacySessionFile, token_path: &Path) -> Option<String> {
        if let Some(file) = self
            .inner
            .read_legacy_json::<LegacyTokenFile>(token_path)
            .await
        {
            let owners_match = file
                .profile_id
                .as_deref()
                .map(|owner| owner.eq_ignore_ascii_case(&session.profile.id))
                .unwrap_or(true);
            if owners_match && !file.token.trim().is_empty() {
                return Some(file.token);
            }
        }
        let fallback = session.token.trim();
        if fallback.is_empty() {
            None
        } else {
            Some(session.token.clone())
        }
    }
}
