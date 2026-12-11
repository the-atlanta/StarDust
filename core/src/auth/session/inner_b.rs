use super::*;

impl SessionInner {
    pub(super) async fn token_for_scope(&self, scope: &str) -> Result<Option<String>> {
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

    pub(super) fn purpose_allowed(expected: ExpectedPurpose, purpose: &str) -> bool {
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

    pub(super) async fn poll_challenge(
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
            if let Some(tokens) = self.take_redeemed(op_id) {
                return Ok(PollOutcome::Approved(tokens));
            }
            let status = self.api.challenge(&initial.challenge_id).await;
            // Код мог погасить challenge, пока шёл запрос статуса.
            if let Some(tokens) = self.take_redeemed(op_id) {
                return Ok(PollOutcome::Approved(tokens));
            }
            match status {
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
                    if dto.hint.is_some() {
                        self.registry.set_hint(op_id, dto.hint.clone());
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
            backoff = (backoff * 2).min(std::time::Duration::from_secs(3));
        }
    }
}
