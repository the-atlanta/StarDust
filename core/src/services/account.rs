//! Тонкий proto-адаптер: AccountApi + рендер модели → AccountService.

use std::pin::Pin;
use std::sync::Arc;

use futures_util::Stream;

use tonic::{Request, Response, Status};

use crate::account::AccountApi;
use crate::assets::{LiveAssets, SkinModel};
use crate::error::{DomainError, ErrorKind};
use crate::proto::account_service_server::AccountService;
use crate::proto::{
    AccountProfile, ChangePasswordRequest, ChangeUsernameRequest, Empty, ImportSkinRequest,
    NameBadge, NameGradient, PasswordRequest, RenderPlayerRequest,
    RenderTextRequest, RenderTextResponse, RenderTurntableRequest, SetNameStyleRequest, SkinModel as SkinModelProto,
    TurntableFrame, UploadSkinRequest,
};
use crate::render::font::{GameFont, Run};
use crate::render::{PlayerRenderer, Shot};
use crate::services::error_map::domain_to_status;

pub struct AccountServiceImpl {
    api: AccountApi,
    assets: Arc<LiveAssets>,
    renderer: PlayerRenderer,
    font: GameFont,
    auth_url: String,
}

impl AccountServiceImpl {
    pub fn new(api: AccountApi, assets: Arc<LiveAssets>, font: GameFont, auth_url: String) -> Self {
        Self { api, assets, renderer: PlayerRenderer::default(), font, auth_url }
    }
}

fn ok(result: crate::error::Result<()>) -> Result<Response<Empty>, Status> {
    result.map(|()| Response::new(Empty {})).map_err(domain_to_status)
}

/// "#rrggbb"; пустая или битая строка - `None`.
fn rgb(hex: &str) -> Option<[u8; 3]> {
    let digits = hex.strip_prefix('#').unwrap_or(hex);
    let value = u32::from_str_radix(digits, 16).ok().filter(|_| digits.len() == 6)?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

#[tonic::async_trait]
impl AccountService for AccountServiceImpl {
    async fn get_profile(&self, _: Request<Empty>) -> Result<Response<AccountProfile>, Status> {
        let o = self.api.overview().await.map_err(domain_to_status)?;
        let badges = o.style.available_badges.into_iter();
        let gradients = o.style.available_gradients.into_iter();
        Ok(Response::new(AccountProfile {
            username: o.username,
            uuid: o.uuid,
            is_admin: o.is_admin,
            telegram_linked: o.telegram_linked,
            ban_reason: o.ban_reason,
            badges: badges
                .map(|b| NameBadge { id: b.id, emoji: b.emoji, label: b.label, color: b.color })
                .collect(),
            gradients: gradients
                .map(|g| NameGradient {
                    id: g.id,
                    label: g.label,
                    color_start: g.color_start,
                    color_end: g.color_end,
                })
                .collect(),
            active_badge_id: o.style.active_badge_id,
            active_gradient_id: o.style.active_gradient_id,
            coins: o.coins,
            playtime_secs: o.playtime_secs,
            last_joined_at: o.last_joined_at,
        }))
    }

    async fn set_name_style(&self, r: Request<SetNameStyleRequest>) -> Result<Response<Empty>, Status> {
        let r = r.into_inner();
        ok(self.api.set_style(r.badge_id, r.gradient_id).await)
    }

    async fn change_username(&self, r: Request<ChangeUsernameRequest>) -> Result<Response<Empty>, Status> {
        ok(self.api.change_username(&r.into_inner().new_username).await)
    }

    async fn change_password(&self, r: Request<ChangePasswordRequest>) -> Result<Response<Empty>, Status> {
        let r = r.into_inner();
        ok(self.api.change_password(&r.current_password, &r.new_password).await)
    }

    async fn unlink_telegram(&self, r: Request<PasswordRequest>) -> Result<Response<Empty>, Status> {
        ok(self.api.unlink_telegram(&r.into_inner().password).await)
    }

    async fn delete_account(&self, r: Request<PasswordRequest>) -> Result<Response<Empty>, Status> {
        ok(self.api.delete_account(&r.into_inner().password).await)
    }

    async fn upload_skin(&self, r: Request<UploadSkinRequest>) -> Result<Response<Empty>, Status> {
        let r = r.into_inner();
        ok(self.api.upload_skin(&r.png, r.model == SkinModelProto::Slim as i32).await)
    }

    async fn import_skin(&self, r: Request<ImportSkinRequest>) -> Result<Response<Empty>, Status> {
        let r = r.into_inner();
        ok(self.api.import_skin(&r.source, r.keep_synced).await)
    }

    async fn render_text(
        &self,
        request: Request<RenderTextRequest>,
    ) -> Result<Response<RenderTextResponse>, Status> {
        let r = request.into_inner();
        let runs = r
            .runs
            .into_iter()
            .map(|t| Run {
                color: rgb(&t.color).unwrap_or([255; 3]),
                end_color: rgb(&t.end_color),
                text: t.text,
            })
            .collect();
        let png = self.font.render(runs, r.scale).await.map_err(domain_to_status)?;
        Ok(Response::new(RenderTextResponse { png }))
    }

    type RenderTurntableStream =
        Pin<Box<dyn Stream<Item = Result<TurntableFrame, Status>> + Send>>;

    async fn render_turntable(
        &self,
        request: Request<RenderTurntableRequest>,
    ) -> Result<Response<Self::RenderTurntableStream>, Status> {
        let request = request.into_inner();
        let frames = request.frames;
        let (shot, has_cape) = self.shot(request.player.unwrap_or_default()).await?;
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let renderer = self.renderer.clone();
        let bake = tokio::spawn(async move { renderer.turntable(shot, frames, tx).await });
        let stream = futures_util::stream::unfold((rx, Some(bake)), move |(mut rx, bake)| async move {
            if let Some((index, png)) = rx.recv().await {
                return Some((Ok(TurntableFrame { index, png, has_cape }), (rx, bake)));
            }
            // Канал закрыт: сообщить, если запекание не удалось.
            match bake?.await {
                Ok(Err(err)) => Some((Err(domain_to_status(err)), (rx, None))),
                _ => None,
            }
        });
        Ok(Response::new(Box::pin(stream)))
    }
}

impl AccountServiceImpl {
    /// Что рисовать: свой скин и плащ из ассетов или примеряемый PNG.
    async fn shot(&self, r: RenderPlayerRequest) -> Result<(Shot, bool), Status> {
        let me = self.api.session().get_session().await.map_err(domain_to_status)?;
        let me = me.ok_or_else(|| {
            domain_to_status(DomainError::new(ErrorKind::Unauthorized, "auth.no_session", false))
        })?;
        // Свой скин может быть не задан: для превью чужого PNG он не нужен.
        let own = self.assets.account_skin(&self.auth_url, &me.profile_id, false).await;
        let mut slim = match r.model {
            m if m == SkinModelProto::Slim as i32 => Some(true),
            m if m == SkinModelProto::Classic as i32 => Some(false),
            _ => None,
        };
        let (skin_png, cape_png) = match (r.skin_png, own) {
            (Some(png), own) => (png, own.ok().and_then(|o| o.cape_png)),
            (None, own) => {
                let own = own.map_err(domain_to_status)?;
                slim = Some(own.model == SkinModel::Slim);
                (own.png, own.cape_png)
            }
        };
        let has_cape = cape_png.is_some();
        let shot = Shot {
            skin_png,
            cape_png: cape_png.filter(|_| !r.hide_cape),
            slim,
            yaw: r.yaw_degrees,
            pitch: r.pitch_degrees,
            width: r.width,
            height: r.height,
            pose: r.pose,
        };
        Ok((shot, has_cape))
    }
}
