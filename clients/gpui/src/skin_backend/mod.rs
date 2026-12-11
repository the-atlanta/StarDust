//! Два бэкенда рендера скина в одном крейте.
//!
//! - [`Backend::Reference`] (`STARDUST_GPUI_SKIN_BACKEND=reference`) - эталон:
//!   каждый кадр честно растеризует позу из настоящей текстуры через
//!   [`skin::render_pose_bitmap`] (перспектива, скелет, шляпа, плащ).
//! - [`Backend::Optimized`] (по умолчанию) - НЕ псевдо-3D: тот же самый
//!   reference-рендер, но с точным кешем кадров. Ключ - квантованная поза
//!   (вид анимации, фаза на сетке 30 fps, yaw с шагом 1°, присед/мах).
//!   Попадание в кеш = кадр, попиксельно совпадающий с живым reference,
//!   потому что это и есть его вывод, сохранённый как есть.
//!
//! Пауза при простое >3с и потере фокуса - как в оригинальном вьюере.

use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

use crate::mc_bb::HeroSequence;
use crate::mc_model;

use gpui::{prelude::*, px, AnimationExt as _, ImageSource, IntoElement, RenderImage};

use crate::skin::{self, animation_pose, AnimationKind, CapeTexture, Pose, SkinModel, SkinTexture};


pub const VIEW_W: f32 = 240.;
pub const VIEW_H: f32 = 340.;

/// Базовый yaw модели (совпадает с Pose::default).
pub const BASE_YAW: f32 = 0.;
/// Диапазон поворота мышью вокруг базового yaw.
pub const YAW_RANGE: f32 = 60.;
/// Кап обновления анимации: фаза квантуется на эту сетку.
pub const FPS_CAP: f32 = 30.;
/// Шаг квантования yaw: 1°.
pub const YAW_STEP: f32 = 1.;

// ── Выбор бэкенда ──────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    Reference,
    Optimized,
}

impl Backend {
    /// `STARDUST_GPUI_SKIN_BACKEND=reference|optimized` (по умолчанию optimized).
    pub fn from_env() -> Self {
        match crate::env_gate::var("STARDUST_GPUI_SKIN_BACKEND").as_deref() {
            Some("reference") => Self::Reference,
            _ => Self::Optimized,
        }
    }
}

// ── Кеш кадров ────────────────────────────────────────────────────

/// Ключ кадра: всё, что влияет на позу.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FrameKey(u64);

/// Ограниченный кеш отрендеренных кадров (LRU).
pub struct FrameCache {
    frames: HashMap<FrameKey, std::sync::Arc<RenderImage>>,
    order: VecDeque<FrameKey>,
    capacity: usize,
}

impl FrameCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            frames: HashMap::new(),
            order: VecDeque::new(),
            capacity: capacity.max(1),
        }
    }

    pub fn get(&mut self, key: FrameKey) -> Option<std::sync::Arc<RenderImage>> {
        let frame = self.frames.get(&key).cloned()?;
        self.order.retain(|entry| *entry != key);
        self.order.push_back(key);
        Some(frame)
    }

    /// Возвращает вытесненный кадр: его надо отдать `Window::drop_image`,
    /// иначе тайл остаётся в sprite-атласе GPUI навсегда (было ~40 МБ/с).
    #[must_use]
    pub fn insert(&mut self, key: FrameKey, frame: std::sync::Arc<RenderImage>) -> Option<std::sync::Arc<RenderImage>> {
        if let Some(old) = self.frames.insert(key, frame) {
            return Some(old);
        }
        self.order.push_back(key);
        if self.order.len() > self.capacity {
            return self.order.pop_front().and_then(|oldest| self.frames.remove(&oldest));
        }
        None
    }

    /// Опустошить кеш (сменился скин); кадры отдать `Window::drop_image`.
    #[must_use]
    pub fn clear(&mut self) -> Vec<std::sync::Arc<RenderImage>> {
        self.order.clear();
        self.frames.drain().map(|(_, frame)| frame).collect()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }
}

// ── Состояние вьюера ──────────────────────────────────────────────

/// Состояние скин-вьюера: поворот с инерцией, анимации, паузы.
pub struct Viewer {
    pub backend: Backend,
    pub yaw: f32,
    /// Полярный угол камеры (phi), градусы от +Y; OrbitControls 10°..170°.
    pub phi: f32,
    /// Дистанция камеры (zoom), 20..200.
    pub distance: f32,
    velocity: f32,
    dragging: bool,
    drag_anchor_x: f32,
    drag_anchor_y: f32,
    show_started: Instant,
    show_played: bool,
    wave_started: Option<Instant>,
    pub crouched: bool,
    last_interaction: Instant,
    last_tick: Instant,
    animation_started: Instant,
    last_click: Option<Instant>,
    float_clock: f32,
    /// Замороженная фаза анимации: в паузе обе стороны рендерят одно и то же.
    paused_state: bool,
    frozen_phase: f32,
    /// Дословный плейлист show→idle на портированных треках.
    pub sequence: HeroSequence,
    last_tick_yaw: f32,
}

pub(crate) mod viewer;
pub(crate) mod viewer_frame;
pub(crate) mod render;
#[cfg(test)]
mod tests;
pub(crate) use render::*;
