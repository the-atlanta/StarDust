use super::*;
use std::hash::{Hash as _, Hasher as _};

impl Viewer {
    /// Длительность цикла текущей анимации (для квантования фазы).
    pub(crate) fn cycle_seconds(&self, kind: AnimationKind) -> f32 {
        match kind {
            AnimationKind::Show => 0.8,
            AnimationKind::Wave => 1.0,
            AnimationKind::Crouch => 1.0,
            AnimationKind::Idle => 6.0,
        }
    }

    /// Номер шага фазы на сетке 30 fps (кап обновления анимации).
    pub(crate) fn phase_step(&self, now: Instant, kind: AnimationKind) -> u32 {
        let elapsed = match kind {
            AnimationKind::Show => now.duration_since(self.show_started).as_secs_f32(),
            AnimationKind::Wave => self
                .wave_started
                .map(|started| now.duration_since(started).as_secs_f32())
                .unwrap_or(0.),
            AnimationKind::Crouch => 0.,
            AnimationKind::Idle => now.duration_since(self.animation_started).as_secs_f32(),
        };
        let cycle = self.cycle_seconds(kind);
        ((elapsed / cycle).clamp(0., 0.9999) * cycle * FPS_CAP).floor() as u32
    }

    /// Фаза анимации 0..1 на квантованной сетке.
    pub fn phase(&self, now: Instant) -> f32 {
        if self.paused_state {
            // Пауза: фаза заморожена - optimized и reference рендерят одно и то же.
            return self.frozen_phase;
        }
        let kind = self.animation(now);
        let step = self.phase_step(now, kind);
        let cycle = self.cycle_seconds(kind);
        ((step as f32 / FPS_CAP) / cycle).clamp(0., 1.)
    }

    /// Квантованный yaw (1°): и поза, и ключ кеша используют одно значение.
    pub fn quantized_yaw(&self) -> f32 {
        (self.yaw / YAW_STEP).round() * YAW_STEP
    }

    /// Ключ кеша: вид анимации + шаг фазы + yaw + присед/мах.
    pub fn frame_key(&self, now: Instant) -> FrameKey {
        let kind = self.animation(now);
        let step = self.phase_step(now, kind);
        let yaw = self.quantized_yaw() as i32;
        let phi = self.phi.round() as i32;
        let distance = (self.distance * 2.).round() as i32;
        let sequence = self.sequence_step();
        let kind_bits = match kind {
            AnimationKind::Idle => 0u64,
            AnimationKind::Show => 1,
            AnimationKind::Wave => 2,
            AnimationKind::Crouch => 3,
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        // Скелетный путь (idle/show) от фазы не зависит - только wave/crouch.
        let step = if matches!(kind, AnimationKind::Wave | AnimationKind::Crouch) { step } else { 0 };
        (kind_bits, step, yaw, phi, distance, sequence, self.crouched).hash(&mut hasher);
        FrameKey(hasher.finish())
    }

    /// Поза для ReferenceBackend и для рендера кадра в кеш.
    pub fn pose(&self, now: Instant) -> Pose {
        let mut pose = animation_pose(self.animation(now), self.phase(now), self.quantized_yaw());
        pose.pitch = 90. - self.phi;
        pose.zoom = self.distance;
        pose.lift = -self.float_offset();
        pose
    }

    /// Скелет из дословного плейлиста show→idle (AnimationController на треках).
    pub fn skeleton(&self) -> &mc_model::Skeleton {
        &self.sequence.controller.skeleton
    }

    /// Шаг времени для ключа кеша: кадр обновляется не чаще 60 раз в секунду
    /// (анимация и парение идут по этим часам).
    pub fn sequence_step(&self) -> u32 {
        (self.float_clock * 60.) as u32
    }
}
