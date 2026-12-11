//! Demo AccountService: фикстурный профиль, изменения недоступны.

use tonic::{Request, Response, Status};

use crate::proto::account_service_server::AccountService;
use crate::proto::{
    AccountProfile, ChangePasswordRequest, ChangeUsernameRequest, Empty, ImportSkinRequest,
    NameBadge, NameGradient, PasswordRequest, 
    RenderTextRequest, RenderTextResponse, RenderTurntableRequest, TurntableFrame, SetNameStyleRequest, UploadSkinRequest,
};

#[derive(Clone, Default)]
pub struct DemoAccountService;

fn refused() -> Result<Response<Empty>, Status> {
    Err(Status::failed_precondition("account.demo_mode"))
}

#[tonic::async_trait]
impl AccountService for DemoAccountService {
    async fn get_profile(&self, _: Request<Empty>) -> Result<Response<AccountProfile>, Status> {
        Ok(Response::new(AccountProfile {
            username: "DemoPlayer".to_string(),
            uuid: "00000000000000000000000000000000".to_string(),
            badges: vec![NameBadge { id: 1, emoji: "★".into(), label: "Star".into(), color: "#ff7ad9".into() }],
            gradients: vec![NameGradient {
                id: 1,
                label: "Dusk".into(),
                color_start: "#ff7ad9".into(),
                color_end: "#8f6bff".into(),
            }],
            playtime_secs: Some(36_000),
            last_joined_at: Some("2026-12-08T14:20:00+03:00".to_string()),
            ..Default::default()
        }))
    }
    async fn set_name_style(&self, _: Request<SetNameStyleRequest>) -> Result<Response<Empty>, Status> {
        refused()
    }
    async fn change_username(&self, _: Request<ChangeUsernameRequest>) -> Result<Response<Empty>, Status> {
        refused()
    }
    async fn change_password(&self, _: Request<ChangePasswordRequest>) -> Result<Response<Empty>, Status> {
        refused()
    }
    async fn unlink_telegram(&self, _: Request<PasswordRequest>) -> Result<Response<Empty>, Status> {
        refused()
    }
    async fn delete_account(&self, _: Request<PasswordRequest>) -> Result<Response<Empty>, Status> {
        refused()
    }
    async fn upload_skin(&self, _: Request<UploadSkinRequest>) -> Result<Response<Empty>, Status> {
        refused()
    }
    async fn import_skin(&self, _: Request<ImportSkinRequest>) -> Result<Response<Empty>, Status> {
        refused()
    }
    async fn render_text(
        &self,
        _: Request<RenderTextRequest>,
    ) -> Result<Response<RenderTextResponse>, Status> {
        Err(Status::failed_precondition("account.demo_mode"))
    }
    type RenderTurntableStream = tokio_stream::Empty<Result<TurntableFrame, Status>>;
    async fn render_turntable(
        &self,
        _: Request<RenderTurntableRequest>,
    ) -> Result<Response<Self::RenderTurntableStream>, Status> {
        Err(Status::failed_precondition("account.demo_mode"))
    }
}
