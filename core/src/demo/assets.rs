//! Demo AssetsService: PNG-фикстуры генерируются кодом в рантайме
//! (скин DemoPlayer 64x64, иконка предмета 16x16) — сеть не нужна.

use tonic::{Request, Response, Status};

use crate::assets::png;
use crate::proto::assets_service_server::AssetsService;
use crate::proto::{
    AssetSource, GetItemIconRequest, GetItemIconResponse, GetPlayerSkinRequest,
    GetPlayerSkinResponse, SkinModel,
};
use crate::services::error_map::domain_to_status;
use crate::error::{DomainError, ErrorKind};

#[derive(Clone, Default)]
pub struct DemoAssetsService {
    /// Если игра уже скачана, значки предметов берём из неё.
    pub root: std::path::PathBuf,
}

fn demo_skin_png() -> Vec<u8> {
    let (w, h) = (64usize, 64usize);
    let mut rgba = vec![0u8; w * h * 4];
    let put = |rgba: &mut Vec<u8>, x: usize, y: usize, c: [u8; 4]| {
        let i = (y * w + x) * 4;
        rgba[i..i + 4].copy_from_slice(&c);
    };
    for y in 0..h {
        for x in 0..w {
            put(&mut rgba, x, y, [70, 120, 190, 255]);
        }
    }
    // Голова (классическая раскладка: x 8..16, y 8..16).
    for y in 8..16 {
        for x in 8..16 {
            put(&mut rgba, x, y, [222, 184, 135, 255]);
        }
    }
    // Тело.
    for y in 16..48 {
        for x in 16..40 {
            put(&mut rgba, x, y, [40, 80, 160, 255]);
        }
    }
    png::encode_rgba(w as u32, h as u32, &rgba)
}

fn demo_item_png(item_id: &str) -> Vec<u8> {
    let (w, h) = (16usize, 16usize);
    let is_diamond = item_id.contains("diamond");
    let base: [u8; 4] = if is_diamond { [90, 225, 235, 255] } else { [180, 180, 180, 255] };
    let edge: [u8; 4] = if is_diamond { [40, 160, 175, 255] } else { [110, 110, 110, 255] };
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let on_edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            let i = (y * w + x) * 4;
            rgba[i..i + 4].copy_from_slice(if on_edge { &edge } else { &base });
        }
    }
    png::encode_rgba(w as u32, h as u32, &rgba)
}

#[tonic::async_trait]
impl AssetsService for DemoAssetsService {
    async fn get_player_skin(
        &self,
        request: Request<GetPlayerSkinRequest>,
    ) -> Result<Response<GetPlayerSkinResponse>, Status> {
        let req = request.into_inner();
        let full = demo_skin_png();
        let skin_png = if req.head_only {
            png::crop_head_png(&full).ok_or_else(|| {
                domain_to_status(DomainError::new(ErrorKind::Unspecified, "assets.head_crop_failed", false))
            })?
        } else {
            full
        };
        Ok(Response::new(GetPlayerSkinResponse {
            markup_json: None,
            skin_png,
            model: SkinModel::Classic as i32,
            cape_png: None,
            source: AssetSource::Demo as i32,
        }))
    }

    async fn get_item_icon(
        &self,
        request: Request<GetItemIconRequest>,
    ) -> Result<Response<GetItemIconResponse>, Status> {
        let req = request.into_inner();
        if req.item_id.trim().is_empty() {
            return Err(domain_to_status(DomainError::new(
                ErrorKind::InvalidInput,
                "assets.bad_item_id",
                false,
            )));
        }
        Ok(Response::new(GetItemIconResponse {
            png: crate::assets::game_files::item_texture(&self.root, &req.version, &req.item_id)
                .unwrap_or_else(|| demo_item_png(&req.item_id)),
            placeholder: None,
            source: AssetSource::Demo as i32,
        }))
    }
}
