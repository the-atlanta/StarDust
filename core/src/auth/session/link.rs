//! Привязка Telegram и вход по коду из бота.

use super::*;
use crate::auth::api::TelegramLinkDto;

impl SessionInner {
    pub(super) fn await_code(&self, op_id: &str, challenge_id: &str) {
        let pending = PendingCode { challenge_id: challenge_id.to_string(), redeemed: None };
        self.lock_codes().insert(op_id.to_string(), pending);
    }

    pub(super) fn take_redeemed(&self, op_id: &str) -> Option<TokenBundle> {
        self.lock_codes().get_mut(op_id).and_then(|p| p.redeemed.take())
    }

    fn lock_codes(&self) -> std::sync::MutexGuard<'_, HashMap<String, PendingCode>> {
        self.codes.lock().expect("SessionActor codes mutex отравлен")
    }
}

impl SessionActor {
    /// Вводит код 2FA для идущей операции входа по паролю. Неверный код не
    /// завершает операцию: можно ввести другой или нажать кнопку в боте.
    pub async fn submit_code(&self, op_id: &str, code: &str) -> Result<()> {
        let code = code.trim();
        if code.is_empty() || code.len() > 16 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(DomainError::new(ErrorKind::InvalidInput, "auth.invalid_code", false));
        }
        let challenge_id = self
            .inner
            .lock_codes()
            .get(op_id)
            .map(|p| p.challenge_id.clone())
            .ok_or_else(|| {
                DomainError::new(ErrorKind::NotFound, "auth.operation_not_found", false)
            })?;
        let tokens = self.inner.api.submit_code(&challenge_id, code).await.map_err(|err| {
            match err.kind {
                ErrorKind::Unauthorized => {
                    DomainError::new(ErrorKind::Unauthorized, "auth.invalid_code", true)
                }
                _ => err,
            }
        })?;
        if let Some(pending) = self.inner.lock_codes().get_mut(op_id) {
            pending.redeemed = Some(tokens);
        }
        Ok(())
    }

    /// Токен лаунчера для запросов вкладки «Аккаунт» (только внутри ядра).
    pub(crate) async fn account_token(&self) -> Result<String> {
        self.require_token().await
    }

    /// Новый ник в кэше профиля после смены на сервере; uuid и токены те же.
    pub(crate) async fn rename_cached(&self, username: &str) -> Result<()> {
        self.inner.rename_cached(username).await
    }

    async fn require_token(&self) -> Result<String> {
        self.access_token("launcher")
            .await?
            .ok_or_else(|| DomainError::new(ErrorKind::Unauthorized, "auth.no_session", false))
    }

    pub async fn telegram_link_start(&self) -> Result<TelegramLinkDto> {
        let token = self.require_token().await?;
        self.inner.api.telegram_link_start(&token).await
    }

    pub async fn telegram_linked(&self) -> Result<bool> {
        let token = self.require_token().await?;
        self.inner.api.telegram_linked(&token).await
    }
}
