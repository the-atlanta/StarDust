//! Тонкий proto-адаптер auth: доменный `SessionActor` + реестр операций.
//! Токены в ответах отсутствуют по построению (в proto нет их полей).

use std::pin::Pin;
use std::sync::Arc;

use futures_util::Stream;
use tonic::{Request, Response, Status};

use crate::auth::session::{Profile, SessionActor};
use crate::operations::OperationRegistry;
use crate::proto::auth_service_server::AuthService;
use crate::error::{DomainError, ErrorKind};
use crate::proto::{
    CancelOperationRequest, ConfirmResetRequest, CredentialsRequest, Empty, FinishPasskeyLoginRequest,
    FinishPasskeyRegistrationRequest, OperationSnapshot, OperationStarted, PasswordlessRequest,
    Profile as ProfileProto, SessionState, StartPasskeyLoginRequest, StartPasskeyLoginResponse,
    StartPasskeyRegistrationRequest, StartPasskeyRegistrationResponse, SubscribeOperationRequest,
    AccountInfo, SubmitCodeRequest, TelegramLink,
};
use crate::services::error_map::{domain_to_status, snapshot_to_proto};

#[derive(Clone)]
pub struct AuthServiceImpl {
    auth: SessionActor,
    registry: Arc<OperationRegistry>,
}

impl AuthServiceImpl {
    pub fn new(auth: SessionActor, registry: Arc<OperationRegistry>) -> Self {
        Self { auth, registry }
    }
}

fn started(operation_id: String) -> Response<OperationStarted> {
    Response::new(OperationStarted { operation_id })
}

fn passkey_not_implemented() -> Status {
    domain_to_status(DomainError::new(
        ErrorKind::Unspecified,
        "passkey.backend_not_implemented",
        false,
    ))
}

fn profile_to_proto(profile: &Profile) -> ProfileProto {
    ProfileProto {
        profile_id: profile.profile_id.clone(),
        username: profile.username.clone(),
        banned: profile.banned,
    }
}

#[tonic::async_trait]
impl AuthService for AuthServiceImpl {
    async fn login(
        &self,
        request: Request<CredentialsRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        let req = request.into_inner();
        let op = self
            .auth
            .login(req.username, req.password)
            .await
            .map_err(domain_to_status)?;
        Ok(started(op))
    }

    async fn register(
        &self,
        request: Request<CredentialsRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        let req = request.into_inner();
        let op = self
            .auth
            .register(req.username, req.password)
            .await
            .map_err(domain_to_status)?;
        Ok(started(op))
    }

    async fn start_passwordless(
        &self,
        request: Request<PasswordlessRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        let op = self
            .auth
            .start_passwordless(request.into_inner().username)
            .await
            .map_err(domain_to_status)?;
        Ok(started(op))
    }

    async fn start_password_reset(
        &self,
        request: Request<PasswordlessRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        let op = self
            .auth
            .start_password_reset(request.into_inner().username)
            .await
            .map_err(domain_to_status)?;
        Ok(started(op))
    }

    async fn confirm_password_reset(
        &self,
        request: Request<ConfirmResetRequest>,
    ) -> Result<Response<Empty>, Status> {
        let req = request.into_inner();
        self.auth
            .confirm_password_reset(req.username, req.challenge_id, req.code, req.new_password)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(Empty {}))
    }

    async fn logout(&self, _request: Request<Empty>) -> Result<Response<Empty>, Status> {
        self.auth.logout().await.map_err(domain_to_status)?;
        Ok(Response::new(Empty {}))
    }

    async fn cancel_operation(
        &self,
        request: Request<CancelOperationRequest>,
    ) -> Result<Response<Empty>, Status> {
        self.auth
            .cancel_operation(&request.into_inner().operation_id)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(Empty {}))
    }

    // Пасс-кей: контракт и клиентский флоу есть, верификация бэкенда —
    // V2 (сегодня на бэкенде только вход через Telegram). Честная ошибка,
    // без сети к выдуманным эндпоинтам и без фейковой верификации.
    async fn start_passkey_registration(
        &self,
        _request: Request<StartPasskeyRegistrationRequest>,
    ) -> Result<Response<StartPasskeyRegistrationResponse>, Status> {
        Err(passkey_not_implemented())
    }

    async fn finish_passkey_registration(
        &self,
        _request: Request<FinishPasskeyRegistrationRequest>,
    ) -> Result<Response<Empty>, Status> {
        Err(passkey_not_implemented())
    }

    async fn start_passkey_login(
        &self,
        _request: Request<StartPasskeyLoginRequest>,
    ) -> Result<Response<StartPasskeyLoginResponse>, Status> {
        Err(passkey_not_implemented())
    }

    async fn finish_passkey_login(
        &self,
        _request: Request<FinishPasskeyLoginRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        Err(passkey_not_implemented())
    }

    async fn get_session(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<SessionState>, Status> {
        let profile = self.auth.get_session().await.map_err(domain_to_status)?;
        Ok(Response::new(SessionState {
            authenticated: profile.is_some(),
            profile: profile.as_ref().map(profile_to_proto),
        }))
    }

    async fn submit_code(
        &self,
        request: Request<SubmitCodeRequest>,
    ) -> Result<Response<Empty>, Status> {
        let req = request.into_inner();
        self.auth
            .submit_code(&req.operation_id, &req.code)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(Empty {}))
    }

    async fn start_telegram_link(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<TelegramLink>, Status> {
        let link = self.auth.telegram_link_start().await.map_err(domain_to_status)?;
        Ok(Response::new(TelegramLink {
            code: link.code,
            bot_username: link.bot_username.unwrap_or_default(),
            deep_link: link.deep_link.unwrap_or_default(),
        }))
    }

    async fn get_account_info(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<AccountInfo>, Status> {
        let telegram_linked = self.auth.telegram_linked().await.map_err(domain_to_status)?;
        Ok(Response::new(AccountInfo { telegram_linked }))
    }

    type SubscribeOperationStream =
        Pin<Box<dyn Stream<Item = Result<OperationSnapshot, Status>> + Send>>;

    async fn subscribe_operation(
        &self,
        request: Request<SubscribeOperationRequest>,
    ) -> Result<Response<Self::SubscribeOperationStream>, Status> {
        let req = request.into_inner();
        let rx = self
            .registry
            .subscribe(&req.operation_id, req.from_seq)
            .map_err(domain_to_status)?;
        let stream = futures_util::stream::unfold(rx, |mut receiver| async move {
            receiver.recv().await.map(|snap| {
                (Ok(snapshot_to_proto(&snap)), receiver)
            })
        });
        Ok(Response::new(Box::pin(stream)))
    }
}
