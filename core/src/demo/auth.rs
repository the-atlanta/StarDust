//! Demo AuthService: всегда залогинен как DemoPlayer, любая попытка
//! входа — успешная демо-операция. Токенов в ответах нет (как в проде).

use std::sync::Arc;

use tonic::{Request, Response, Status};

use super::{start_demo_operation, subscribe_operation_stream, OperationStream, DEMO_PROFILE_ID, DEMO_USERNAME};
use crate::operations::OperationRegistry;
use crate::proto::auth_service_server::AuthService;
use crate::proto::{
    CancelOperationRequest, ConfirmResetRequest, CredentialsRequest, Empty, OperationStarted,
    PasswordlessRequest, Profile as ProfileProto, SessionState, SubscribeOperationRequest,
};

#[derive(Clone)]
pub struct DemoAuthService {
    registry: Arc<OperationRegistry>,
}

impl DemoAuthService {
    pub fn new(registry: Arc<OperationRegistry>) -> Self {
        Self { registry }
    }

    fn started(&self, kind: &str) -> Response<OperationStarted> {
        Response::new(OperationStarted {
            operation_id: start_demo_operation(&self.registry, kind, "auth.authenticated"),
        })
    }
}

#[tonic::async_trait]
impl AuthService for DemoAuthService {
    async fn login(&self, _request: Request<CredentialsRequest>) -> Result<Response<OperationStarted>, Status> {
        Ok(self.started("auth"))
    }

    async fn register(&self, _request: Request<CredentialsRequest>) -> Result<Response<OperationStarted>, Status> {
        Ok(self.started("auth"))
    }

    async fn start_passwordless(
        &self,
        _request: Request<PasswordlessRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        Ok(self.started("auth"))
    }

    async fn start_password_reset(
        &self,
        _request: Request<PasswordlessRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        Ok(self.started("auth"))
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

    async fn get_session(&self, _request: Request<Empty>) -> Result<Response<SessionState>, Status> {
        Ok(Response::new(SessionState {
            authenticated: true,
            profile: Some(ProfileProto {
                profile_id: DEMO_PROFILE_ID.to_string(),
                username: DEMO_USERNAME.to_string(),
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

    type SubscribeOperationStream = OperationStream;

    async fn subscribe_operation(
        &self,
        request: Request<SubscribeOperationRequest>,
    ) -> Result<Response<Self::SubscribeOperationStream>, Status> {
        let req = request.into_inner();
        subscribe_operation_stream(&self.registry, &req.operation_id, req.from_seq)
    }
}
