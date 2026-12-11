//! Рендер модели игрока (оба слоя и плащ) крейтами `skin-*`: клиенты
//! получают готовый PNG и сами ничего не рисуют.

use std::sync::{Arc, Mutex};

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::ImageEncoder;
use tokio::sync::mpsc::Sender;

use skin_core::cloth::Cloth;
use skin_core::collide;
use skin_core::math::{self, Xform};
use skin_core::mesh::Mesh;
use skin_core::pose;
use skin_core::rig::Rig;
use skin_core::skin::{Skin, Texture};
use skin_render::{Camera, Draw, Renderer};

use crate::error::{DomainError, ErrorKind, Result};

pub mod font;

#[cfg(test)]
mod tests;

pub struct Shot {
    pub skin_png: Vec<u8>,
    pub cape_png: Option<Vec<u8>>,
    pub slim: Option<bool>,
    pub yaw: f32,
    pub pitch: f32,
    pub width: u32,
    pub height: u32,
    pub pose: String,
}

const MAX_FRAMES: u32 = 144;

/// GPU-контекст создаётся при первом кадре и живёт вместе с ядром.
#[derive(Clone, Default)]
pub struct PlayerRenderer {
    renderer: Arc<Mutex<Option<Renderer>>>,
}

impl PlayerRenderer {
    /// Запекает `frames` кадров по кругу и отдаёт их в `out` по мере готовности.
    /// Если получатель закрыт, работа прекращается.
    pub async fn turntable(&self, shot: Shot, frames: u32, out: Sender<(u32, Vec<u8>)>) -> Result<()> {
        let slot = self.renderer.clone();
        tokio::task::spawn_blocking(move || {
            let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
            if out.is_closed() {
                return Ok(());
            }
            if slot.is_none() {
                *slot = Some(Renderer::new().map_err(failed)?);
            }
            let renderer = slot.as_ref().expect("renderer создан выше");
            bake(renderer, shot, frames.clamp(1, MAX_FRAMES), out)
        })
        .await
        .map_err(|e| failed(e.to_string()))?
    }
}

/// Порядок кадров: начальный угол, затем круг от крупного шага к мелкому,
/// чтобы вращать можно было сразу.
pub fn bake_order(frames: u32, start: u32) -> Vec<u32> {
    let mut seen = vec![false; frames as usize];
    let mut order = Vec::with_capacity(frames as usize);
    for stride in [8, 4, 2, 1] {
        for offset in (0..frames).step_by(stride) {
            let index = (start + offset) % frames;
            if !std::mem::replace(&mut seen[index as usize], true) {
                order.push(index);
            }
        }
    }
    order
}

fn failed(detail: String) -> DomainError {
    tracing::warn!(%detail, "player render failed");
    DomainError::new(ErrorKind::CorruptState, "render.failed", false)
}

fn texture(png: &[u8]) -> Result<Texture> {
    let image = image::load_from_memory(png)
        .map_err(|_| DomainError::new(ErrorKind::InvalidInput, "render.bad_png", false))?
        .to_rgba8();
    let (width, height) = image.dimensions();
    Ok(Texture { width, height, pixels: image.into_raw() })
}

fn bake(renderer: &Renderer, shot: Shot, frames: u32, out: Sender<(u32, Vec<u8>)>) -> Result<()> {
    let skin = Skin::new(texture(&shot.skin_png)?, shot.slim).map_err(failed)?;
    // Рендерер принимает только обычный плащ 64x32.
    let cape = shot
        .cape_png
        .as_deref()
        .and_then(|png| texture(png).ok())
        .filter(|t| t.width == 64 && t.height == 32);
    let rig = Rig::player(skin.slim);
    let mesh = Mesh::player(&rig, &skin, false);
    let mut stance = rig.rest_pose();
    let name = if shot.pose.is_empty() { "stand" } else { &shot.pose };
    if let Some(json) = pose::builtin(name) {
        pose::parse(json, &rig).map_err(failed)?.apply(&rig, &mut stance, 0., 1., false);
    }
    let place = Xform { rot: math::quat_euler([0.; 3]), pos: [0.; 3] };
    let matrices = rig.skin_matrices(&stance, place);
    let posed = mesh.posed(&matrices);
    let cloth = cape.is_some().then(|| {
        let anchor = matrices[rig.bone("cape")];
        let boxes = collide::body_boxes(&rig, &matrices);
        let mut cloth = Cloth::with_params(anchor, &boxes, 1.0, 0.3);
        // Дать ткани улечься.
        for _ in 0..90 {
            cloth.advance(1. / 60., anchor, &boxes);
        }
        cloth
    });
    let avatar = renderer.avatar(&skin, cape.as_ref()).map_err(failed)?;
    let draws = [Draw { avatar: &avatar, mesh: &mesh, posed: &posed, cape: cloth.as_ref() }];
    let (width, height) = (shot.width.clamp(64, 1024), shot.height.clamp(64, 1024));
    let step = 360. / frames as f32;
    let start = (shot.yaw.rem_euclid(360.) / step).round() as u32 % frames;
    for index in bake_order(frames, start) {
        let camera = Camera {
            yaw: index as f32 * step,
            pitch: shot.pitch.clamp(-45., 45.),
            distance: 44.,
            target: [0., 16.5, 0.],
            fov: 45.,
        };
        let frame = renderer.render(&draws, &camera, width, height, None).map_err(failed)?;
        if out.blocking_send((index, encode(&frame.pixels, width, height)?)).is_err() {
            break;
        }
    }
    Ok(())
}

/// Быстрое сжатие: кадры живут только в памяти клиента.
fn encode(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Sub)
        .write_image(pixels, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| failed(e.to_string()))?;
    Ok(out)
}
