//! Дословный перенос сборки треков из Blockbench-данных.
//!
//! Источник: `old_source/launcher/src/animations.ts`
//! (`idleSource`, `BB_SHOW`, `rotation`, `mirror`, `sample`,
//! `convertBlockbenchAnimation`) и `vendor/daidr-ts/src/model/PlayerModel.ts`
//! (`rest`, `pivot`). Значения таблиц записаны как в источнике.

#![allow(dead_code)]

use crate::mc_animation::{
    sample_channel, Animation, AnimationConfig, AnimationController, AnimationTrack,
    ChannelKey, Interpolation, Keyframe,
};
use crate::mc_model::{
    blockbench_rotation, quat_multiply, BoneIndex, ModelVariant, Quat, Skeleton, Vec3,
};


/// `Source` из animations.ts: канал поворотов и позиций кости.
pub struct Source {
    pub bone: BoneIndex,
    pub rotations: &'static [(f32, f32, f32, f32)],
    pub positions: &'static [(f32, f32, f32, f32)],
    /// true для BB_SHOW: ключи используют showBezier() (interpolation: "bezier").
    pub bezier: bool,
}

const fn track(
    bone: BoneIndex,
    rotations: &'static [(f32, f32, f32, f32)],
    positions: &'static [(f32, f32, f32, f32)],
) -> Source {
    Source {
        bone,
        rotations,
        positions,
        bezier: false,
    }
}

/// `showBezier()` из animations.ts: control-точки по нулям, время ±0.1.
const fn show_track(
    bone: BoneIndex,
    rotations: &'static [(f32, f32, f32, f32)],
    positions: &'static [(f32, f32, f32, f32)],
) -> Source {
    Source {
        bone,
        rotations,
        positions,
        bezier: true,
    }
}

/// Готовый трек после конвертации.
pub struct ConvertedTrack {
    pub bone_index: BoneIndex,
    pub samples: Vec<(f32, Quat, Vec3)>,
}

/// `startHeroShowThenIdle` (SkinViewer3D.tsx): SHOW один раз, затем idle;
/// раз в 60с с шансом 20% запускается idle-вариация (в оригинале она одна).
pub struct HeroSequence {
    pub controller: AnimationController,
    variant: ModelVariant,
    pub idle_checks: u32,
    idle_timer: f32,
    rng_state: u32,
    show_started: bool,
    /// Общее время последовательности (фаза колыхания плаща).
    time: f32,
    /// Пружинный долёт плаща: отставание по yaw (градусы) и его скорость.
    cape_lag_deg: f32,
    cape_lag_vel: f32,
    turn_velocity: f32,
    prev_body_yaw_deg: Option<f32>,
}

pub(crate) mod source;
pub(crate) mod rest;
pub(crate) mod convert;
pub(crate) mod apply;
pub(crate) mod hero;
#[cfg(test)]
mod tests;
pub(crate) use source::*;
pub(crate) use rest::*;
pub(crate) use convert::*;
pub(crate) use apply::*;
