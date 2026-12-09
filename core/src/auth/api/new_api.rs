use super::*;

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
