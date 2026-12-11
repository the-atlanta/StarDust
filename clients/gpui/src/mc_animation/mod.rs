//! Дословный порт анимационного контроллера @daidr (MIT).
//!
//! Источники в `vendor/daidr-ts/`:
//! - `src/animation/AnimationController.ts` - интерполяция ключевых кадров,
//!   бинарный поиск, `updateAnimationController`;
//! - `src/animation/easing.ts` - кривые easing;
//! - `src/animation/types.ts` - типы и состояния;
//! - `core/math/quat.ts::quatSlerpMut`, `core/math/vec3.ts::vec3LerpMut`.

#![allow(dead_code)]

use crate::mc_model::{quat_identity, BoneIndex, Quat, Skeleton, Vec3};

// ── src/animation/easing.ts ───────────────────────────────────────


#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlayState {
    Stopped,
    Playing,
    Paused,
}

/// Ключевой кадр: время 0-1, целевой поворот/позиция, easing сегмента.
#[derive(Clone)]
pub struct Keyframe {
    pub time: f32,
    pub rotation: Option<Quat>,
    pub position: Option<Vec3>,
    pub easing: EasingFn,
}

impl Keyframe {
    pub fn new(time: f32) -> Self {
        Self {
            time,
            rotation: None,
            position: None,
            easing: linear,
        }
    }
}

#[derive(Clone)]
pub struct AnimationTrack {
    pub bone_index: BoneIndex,
    pub keyframes: Vec<Keyframe>,
}

#[derive(Clone)]
pub struct Animation {
    pub name: String,
    pub duration: f32,
    pub looped: bool,
    pub tracks: Vec<AnimationTrack>,
}

#[derive(Clone, Copy, Default)]
pub struct AnimationConfig {
    pub speed: Option<f32>,
    pub amplitude: Option<f32>,
}

#[derive(Clone)]
struct AnimationState {
    animation: Animation,
    config: AnimationConfig,
    time: f32,
    play_state: PlayState,
}

/// Контроллер анимации: владеет скелетом и текущей анимацией.
pub struct AnimationController {
    pub skeleton: Skeleton,
    current: Option<AnimationState>,
}

#[derive(Default)]
struct InterpolationResult {
    rotation: Option<Quat>,
    position: Option<Vec3>,
}

// ── src/animation/AnimationController.ts ─────────────────────

pub(crate) mod easing;
pub(crate) mod interpolate;
pub(crate) mod controller;
pub(crate) mod channel;
#[cfg(test)]
mod tests;
pub(crate) use easing::*;
pub(crate) use interpolate::*;
pub(crate) use channel::*;
