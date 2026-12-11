//! Тонкий proto-адаптер ассетов: LiveAssets → AssetsService.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use crate::assets::{AssetSource, LiveAssets, SkinModel};
use crate::auth::session::SessionActor;
use crate::error::{DomainError, ErrorKind};
use crate::proto::assets_service_server::AssetsService;
use crate::proto::{
    AssetSource as AssetSourceProto, GetItemIconRequest, GetItemIconResponse, GetPlayerSkinRequest,
    GetPlayerSkinResponse, SkinModel as SkinModelProto,
};
use crate::services::error_map::domain_to_status;

#[derive(Clone)]
pub struct AssetsServiceImpl {
    assets: Arc<LiveAssets>,
    session: SessionActor,
    auth_url: String,
}

impl AssetsServiceImpl {
    pub fn new(assets: Arc<LiveAssets>, session: SessionActor, auth_url: String) -> Self {
        Self { assets, session, auth_url }
    }

    /// profile_id вошедшего игрока, если запрошен именно он.
    async fn own_profile(&self, req: &GetPlayerSkinRequest) -> Option<String> {
        let me = self.session.get_session().await.ok().flatten()?;
        let by_name = req.username.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&me.username));
        let by_uuid = req.uuid.as_deref().is_some_and(|id| id.replace('-', "") == me.profile_id);
        (by_name || by_uuid).then_some(me.profile_id)
    }
}

fn model_to_proto(model: SkinModel) -> i32 {
    match model {
        SkinModel::Classic => SkinModelProto::Classic as i32,
        SkinModel::Slim => SkinModelProto::Slim as i32,
    }
}

fn source_to_proto(source: AssetSource) -> i32 {
    match source {
        AssetSource::Cache => AssetSourceProto::Cache as i32,
        AssetSource::Network => AssetSourceProto::Network as i32,
    }
}

#[tonic::async_trait]
impl AssetsService for AssetsServiceImpl {
    async fn get_player_skin(
        &self,
        request: Request<GetPlayerSkinRequest>,
    ) -> Result<Response<GetPlayerSkinResponse>, Status> {
        let req = request.into_inner();
        if req.username.is_none() && req.uuid.is_none() {
            return Err(domain_to_status(DomainError::new(
                ErrorKind::InvalidInput,
                "assets.identity_required",
                false,
            )));
        }
        let outcome = match self.own_profile(&req).await {
            Some(id) => self.assets.account_skin(&self.auth_url, &id, req.head_only).await,
            None => {
                self.assets
                    .player_skin(req.username.as_deref(), req.uuid.as_deref(), req.head_only)
                    .await
            }
        }
        .map_err(domain_to_status)?;
        let markup_json = match req.username.as_deref() {
            Some(name) => self.assets.skin_markup(name).await,
            None => None,
        };
        Ok(Response::new(GetPlayerSkinResponse {
            markup_json,
            skin_png: outcome.png,
            model: model_to_proto(outcome.model),
            cape_png: outcome.cape_png,
            source: source_to_proto(outcome.source),
        }))
    }

    async fn get_item_icon(
        &self,
        request: Request<GetItemIconRequest>,
    ) -> Result<Response<GetItemIconResponse>, Status> {
        let req = request.into_inner();
        let outcome = self
            .assets
            .item_icon(&req.version, &req.item_id)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(GetItemIconResponse {
            png: outcome.png.unwrap_or_default(),
            placeholder: outcome.placeholder,
            source: source_to_proto(outcome.source),
        }))
    }
}
