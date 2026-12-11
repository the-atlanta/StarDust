//! Demo AuthService: всегда залогинен как DemoPlayer, любая попытка
//! входа — успешная демо-операция. Токенов в ответах нет (как в проде).

use std::sync::Arc;

use tonic::{Request, Response, Status};

use super::{start_demo_operation, subscribe_operation_stream, OperationStream, DEMO_PROFILE_ID, DEMO_USERNAME};
use crate::operations::OperationRegistry;
use crate::proto::auth_service_server::AuthService;
use crate::error::{DomainError, ErrorKind};
use crate::proto::{
    CancelOperationRequest, ConfirmResetRequest, CredentialsRequest, Empty,
    FinishPasskeyLoginRequest, FinishPasskeyRegistrationRequest, OperationStarted,
    PasskeyLoginOptions, PasskeyRegistrationOptions, PasswordlessRequest,
    Profile as ProfileProto, SessionState, StartPasskeyLoginRequest, StartPasskeyLoginResponse,
    StartPasskeyRegistrationRequest, StartPasskeyRegistrationResponse, SubscribeOperationRequest,
};

#[derive(Clone)]
pub struct DemoAuthService {
    registry: Arc<OperationRegistry>,
    entered_username: Arc<std::sync::Mutex<Option<String>>>,
}

impl DemoAuthService {
    pub fn new(registry: Arc<OperationRegistry>) -> Self {
        Self { registry, entered_username: Arc::new(std::sync::Mutex::new(None)) }
    }

    fn started(&self, kind: &str) -> Response<OperationStarted> {
        Response::new(OperationStarted {
            operation_id: start_demo_operation(&self.registry, kind, "auth.authenticated"),
        })
    }

    fn remember(&self, username: &str) {
        if !username.trim().is_empty() {
            if let Ok(mut slot) = self.entered_username.lock() {
                *slot = Some(username.trim().to_string());
            }
        }
    }
}

#[tonic::async_trait]
impl AuthService for DemoAuthService {
    async fn login(&self, request: Request<CredentialsRequest>) -> Result<Response<OperationStarted>, Status> {
        self.remember(&request.into_inner().username);
        Ok(self.started("auth"))
    }

    async fn register(&self, request: Request<CredentialsRequest>) -> Result<Response<OperationStarted>, Status> {
        self.remember(&request.into_inner().username);
        Ok(self.started("auth"))
    }

    async fn start_passwordless(
        &self,
        request: Request<PasswordlessRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        self.remember(&request.into_inner().username);
        Ok(self.started("auth"))
    }

    async fn start_password_reset(
        &self,
        request: Request<PasswordlessRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        self.remember(&request.into_inner().username);
        let operation_id = start_demo_operation(&self.registry, "auth", "auth.awaiting_telegram");
        self.registry
            .set_challenge_id(&operation_id, "demo-reset-challenge".to_string());
        Ok(Response::new(OperationStarted { operation_id }))
    }

    async fn confirm_password_reset(
        &self,
        _request: Request<ConfirmResetRequest>,
    ) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }

    async fn logout(&self, _request: Request<Empty>) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }

    async fn start_passkey_registration(
        &self,
        request: Request<StartPasskeyRegistrationRequest>,
    ) -> Result<Response<StartPasskeyRegistrationResponse>, Status> {
        let req = request.into_inner();
        if req.username.trim().is_empty() {
            return Err(crate::services::error_map::domain_to_status(DomainError::new(
                ErrorKind::InvalidInput,
                "passkey.username_required",
                false,
            )));
        }
        Ok(Response::new(StartPasskeyRegistrationResponse {
            operation_id: start_demo_operation(&self.registry, "auth", "auth.authenticated"),
            options: Some(PasskeyRegistrationOptions {
                challenge: "demo-passkey-challenge".to_string(),
                rp_id: "localhost".to_string(),
                rp_name: "Stardust (demo)".to_string(),
                user_id: DEMO_PROFILE_ID.to_string(),
                user_name: req.username,
                user_handle: DEMO_PROFILE_ID.as_bytes().to_vec(),
            }),
        }))
    }

    async fn finish_passkey_registration(
        &self,
        request: Request<FinishPasskeyRegistrationRequest>,
    ) -> Result<Response<Empty>, Status> {
        let req = request.into_inner();
        if req.credential_id.is_empty() || req.attestation.is_empty() {
            return Err(crate::services::error_map::domain_to_status(DomainError::new(
                ErrorKind::InvalidInput,
                "passkey.bad_credential",
                false,
            )));
        }
        Ok(Response::new(Empty {}))
    }

    async fn start_passkey_login(
        &self,
        _request: Request<StartPasskeyLoginRequest>,
    ) -> Result<Response<StartPasskeyLoginResponse>, Status> {
        Ok(Response::new(StartPasskeyLoginResponse {
            operation_id: start_demo_operation(&self.registry, "auth", "auth.authenticated"),
            options: Some(PasskeyLoginOptions {
                challenge: "demo-passkey-challenge".to_string(),
                rp_id: "localhost".to_string(),
                allow_credential_ids: vec!["demo-credential".to_string()],
            }),
        }))
    }

    async fn finish_passkey_login(
        &self,
        request: Request<FinishPasskeyLoginRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        let req = request.into_inner();
        if req.credential_id.is_empty() || req.assertion.is_empty() {
            return Err(crate::services::error_map::domain_to_status(DomainError::new(
                ErrorKind::InvalidInput,
                "passkey.bad_credential",
                false,
            )));
        }
        Ok(self.started("auth"))
    }

    async fn get_session(&self, _request: Request<Empty>) -> Result<Response<SessionState>, Status> {
        Ok(Response::new(SessionState {
            authenticated: true,
            profile: Some(ProfileProto {
                profile_id: DEMO_PROFILE_ID.to_string(),
                username: self
                    .entered_username
                    .lock()
                    .ok()
                    .and_then(|slot| slot.clone())
                    .unwrap_or_else(|| DEMO_USERNAME.to_string()),
                banned: false,
            }),
        }))
    }

    async fn cancel_operation(
        &self,
        request: Request<CancelOperationRequest>,
    ) -> Result<Response<Empty>, Status> {
        let req = request.into_inner();
        self.registry.finish(&req.operation_id, "cancelled", None);
        Ok(Response::new(Empty {}))
    }

    // Demo: код принимать не у кого, привязки нет.
    async fn submit_code(
        &self,
        _request: Request<crate::proto::SubmitCodeRequest>,
    ) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }

    async fn start_telegram_link(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<crate::proto::TelegramLink>, Status> {
        Ok(Response::new(crate::proto::TelegramLink {
            code: "DEMO0000".to_string(),
            bot_username: "stardust_demo_bot".to_string(),
            deep_link: String::new(),
        }))
    }

    async fn get_account_info(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<crate::proto::AccountInfo>, Status> {
        Ok(Response::new(crate::proto::AccountInfo { telegram_linked: false }))
    }

    type SubscribeOperationStream = OperationStream;

    async fn subscribe_operation(
        &self,
        request: Request<SubscribeOperationRequest>,
    ) -> Result<Response<Self::SubscribeOperationStream>, Status> {
        let req = request.into_inner();
        subscribe_operation_stream(&self.registry, &req.operation_id, req.from_seq)
    }
}
