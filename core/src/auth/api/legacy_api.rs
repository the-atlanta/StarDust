use super::*;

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
                hint: None,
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
                    hint: value.get("hint").and_then(|h| h.as_str()).map(str::to_string),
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
    async fn submit_code(&self, challenge_id: &str, code: &str) -> Result<TokenBundle> {
        let value = self
            .post_value(
                "/api/login/2fa",
                serde_json::json!({"challenge": challenge_id, "code": code}),
            )
            .await?;
        self.parse_auth_response(&value)
    }

    async fn telegram_link_start(&self, access_token: &str) -> Result<TelegramLinkDto> {
        let url = join_url(&self.base_url, "/api/account/telegram/start");
        let value: serde_json::Value = self
            .backend
            .execute_json(bearer_request("POST", url, access_token), MAX_JSON_BYTES)
            .await?;
        let text = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_string);
        Ok(TelegramLinkDto {
            code: text("code").ok_or_else(bad_response)?,
            bot_username: text("botUsername"),
            deep_link: text("deepLink"),
        })
    }

    async fn telegram_linked(&self, access_token: &str) -> Result<bool> {
        let url = join_url(&self.base_url, "/api/account");
        let value: serde_json::Value = self
            .backend
            .execute_json(bearer_request("GET", url, access_token), MAX_JSON_BYTES)
            .await?;
        value
            .get("telegramLinked")
            .and_then(|v| v.as_bool())
            .ok_or_else(bad_response)
    }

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
            hint: None,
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
            hint: value.get("hint").and_then(|h| h.as_str()).map(str::to_string),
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
