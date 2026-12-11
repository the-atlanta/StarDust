//! Скин игрока: текстура, кеш, 2D-лицо, свечение-площадка и изометрическая
//! модель с позой скелета.
//!
//! Текстура: `STARDUST_GPUI_SKIN` → последний скин из диск-кеша → встроенный
//! `DEFAULT_SKIN` старого лаунчера (`SkinViewer3D.tsx:36`). Модель:
//! `STARDUST_GPUI_SKIN_MODEL=classic|slim`. Плащ: `STARDUST_GPUI_CAPE`.
//!
//! Модель растеризуется в RGBA-буфер (та же проекция, грани, UV и порядок
//! painter's algorithm), а UI показывает её готовой картинкой `img()`.
//! Это эталонный путь (ReferenceBackend); OptimizedBackend запекает кадры
//! из него (см. skin_backend.rs).

use std::{env, fs, path::PathBuf, sync::Arc};

use gpui::Image;

use crate::{
    mc_model,
    raster::{self, Bitmap},
    skin_texture,
};


const TEX_SIZE: usize = 64;

// ── Модель ─────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SkinModel {
    Classic,
    Slim,
}

impl SkinModel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Slim => "slim",
        }
    }

    /// Разбор значения метаданных (`"slim"`/`"classic"`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "slim" => Some(Self::Slim),
            "classic" => Some(Self::Classic),
            _ => None,
        }
    }

    /// Явный override из env (только для тестов/съёмок): в обычном пути
    /// модель приходит из метаданных скина/профиля, см. resolve в home.
    pub fn env_override() -> Option<Self> {
        crate::env_gate::var("STARDUST_GPUI_SKIN_MODEL")
            .and_then(|value| Self::parse(&value))
    }

    pub fn from_env() -> Self {
        Self::env_override().unwrap_or(Self::Classic)
    }

    pub(crate) fn arm_width(self) -> usize {
        match self {
            Self::Classic => 4,
            Self::Slim => 3,
        }
    }
}

// ── Текстура и диск-кеш ────────────────────────────────────────────

/// Текстура скина 64×64 (RGBA).
#[derive(Clone)]
pub struct SkinTexture {
    pixels: Vec<[u8; 4]>,
}

/// Вид анимации скина (упрощённые аналоги IDLE/SHOW/wave/crouch из
/// `animations.ts`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AnimationKind {
    Idle,
    Show,
    Wave,
    Crouch,
}

impl AnimationKind {
    /// Следующая фаза плейлиста после одноразовой анимации.
    pub fn playlist_next(self) -> Self {
        match self {
            Self::Show => Self::Idle,
            other => other,
        }
    }
}

/// Поза скелета в градусах + сдвиг модели.
#[derive(Clone, Copy)]
pub struct Pose {
    /// Поворот модели вокруг Y (drag мышью).
    pub yaw: f32,
    /// Наклон камеры (phi = 90° - pitch).
    pub pitch: f32,
    /// Дистанция камеры (OrbitControls zoom), 20..200.
    pub zoom: f32,
    pub bob: f32,
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub arm_left_x: f32,
    pub arm_left_z: f32,
    pub arm_right_x: f32,
    pub arm_right_z: f32,
    pub leg_left_x: f32,
    pub leg_right_x: f32,
    pub body_x: f32,
    pub body_yaw: f32,
    pub crouch: f32,
    /// Парение: сдвиг картинки вверх в пикселях кадра 240x340 (субпиксельно).
    pub lift: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            // Дефолты @daidr: OrbitControls theta = 0, phi = 90° (Camera.ts/OrbitControls.ts).
            yaw: 0.,
            pitch: 0.,
            zoom: 50.,
            bob: 0.,
            head_yaw: 0.,
            head_pitch: 0.,
            arm_left_x: 0.,
            arm_left_z: 0.,
            arm_right_x: 0.,
            arm_right_z: 0.,
            leg_left_x: 0.,
            leg_right_x: 0.,
            body_x: 0.,
            body_yaw: 0.,
            crouch: 0.,
            lift: 0.,
        }
    }
}

pub(crate) mod texture;
pub(crate) mod avatar;
pub(crate) mod camera;
pub(crate) mod gpu;
pub(crate) mod render;
pub(crate) mod paint;
pub(crate) mod legacy_meta;
#[cfg(test)]
mod tests;
pub(crate) use texture::*;
pub(crate) use avatar::*;
pub(crate) use camera::*;
pub(crate) use render::*;
pub(crate) use paint::*;
