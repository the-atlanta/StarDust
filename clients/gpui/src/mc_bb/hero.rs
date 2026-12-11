use super::*;

impl HeroSequence {
    pub fn new(variant: ModelVariant, rng_seed: u32) -> Self {
        let mut controller = AnimationController::new(crate::mc_model::create_player_skeleton(variant));
        controller.play(show_animation(variant), AnimationConfig::default());
        Self {
            controller,
            variant,
            idle_checks: 0,
            idle_timer: 0.,
            rng_state: rng_seed.max(1),
            show_started: true,
            time: 0.,
            cape_lag_deg: 0.,
            cape_lag_vel: 0.,
            turn_velocity: 0.,
            prev_body_yaw_deg: None,
        }
    }

    pub(crate) fn next_random(&mut self) -> f32 {
        // Детерминированный LCG вместо Math.random: тестируемо.
        self.rng_state = self.rng_state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.rng_state >> 8) as f32 / 16_777_216.
    }

    /// Кадр: `delta_time` секунд. Как `startHeroShowThenIdle` оригинала:
    /// SHOW -> спокойный `hero_idle_placeholder` (фронтальная поза);
    /// вывернутый Blockbench-idle - только one-shot при проверке раз
    /// в 60с с шансом 20%, после него снова placeholder.
    pub fn update(&mut self, delta_time: f32) {
        self.controller.update(delta_time);
        // Плащ: пружинный долёт. В vendor/original отдельной физики нет
        // (кость Cape статична), здесь отставание от поворота тела
        // (yaw_velocity -> lag против доворота) + отлёт назад (pitch)
        // от угловой скорости; в покое затухает к лёгкому sway ±2°.
        self.time += delta_time;
        let body_yaw = body_yaw_deg(&self.controller.skeleton);
        let yaw_velocity = match self.prev_body_yaw_deg {
            Some(previous) => {
                let delta = ((body_yaw - previous + 180.).rem_euclid(360.) - 180.)
                    / delta_time.max(1e-4);
                delta
            }
            None => 0.,
        };
        self.prev_body_yaw_deg = Some(body_yaw);
        // Drag-вращение камеры тоже даёт долёт: note_turn ставит скорость,
        // она затухает экспоненциально и добавляется к скорости тела.
        self.turn_velocity *= (-delta_time * 2.).exp();
        let lag_target = (-(yaw_velocity + self.turn_velocity) * 0.12).clamp(-18., 18.);
        for _ in 0..4 {
            let sub = delta_time / 4.;
            let accel = (lag_target - self.cape_lag_deg) * 40. - self.cape_lag_vel * 7.;
            self.cape_lag_vel += accel * sub;
            self.cape_lag_deg += self.cape_lag_vel * sub;
        }
        let flare = (yaw_velocity.abs() * 0.06).clamp(0., 10.);
        let sway = (self.time * (std::f32::consts::TAU / 2.4)).sin() * 2.;
        if let Some(cape) = self.controller.skeleton.bone_mut(BoneIndex::Cape) {
            cape.rotation = crate::mc_model::quat_from_euler(
                crate::mc_model::deg_to_rad(sway + flare),
                crate::mc_model::deg_to_rad(self.cape_lag_deg),
                0.,
            );
        }
        if self.show_started && self.controller.is_finished() {
            self.show_started = false;
            self.controller.play(
                hero_idle_placeholder_animation(),
                AnimationConfig::default(),
            );
        }
        if !self.show_started {
            if self.controller.current_animation() == Some("idle") {
                // One-shot idle ещё играет: ждём его конца, таймер проверки
                // в это время не идёт (как setTimeout в scheduleHeroCheck).
                if self.controller.is_finished() {
                    self.idle_timer = 0.;
                    self.controller.play(
                        hero_idle_placeholder_animation(),
                        AnimationConfig::default(),
                    );
                }
                return;
            }
            self.idle_timer += delta_time;
            if self.idle_timer >= 60. {
                self.idle_timer -= 60.;
                self.idle_checks += 1;
                if self.next_random() < 0.2 {
                    self.controller.play(idle_animation(self.variant), AnimationConfig::default());
                }
            }
        }
    }

    /// Внешний доворот (drag камеры вьюера, град/с): плащ отстаёт пружиной.
    pub fn note_turn(&mut self, camera_yaw_deg_per_sec: f32) {
        let clamped = camera_yaw_deg_per_sec.clamp(-360., 360.);
        self.turn_velocity += (clamped - self.turn_velocity) * 0.35;
    }

    pub fn is_idle(&self) -> bool {
        !self.show_started
    }
}

/// Yaw тела в градусах из кватерниона кости Body (направление +Z).
fn body_yaw_deg(skeleton: &Skeleton) -> f32 {
    let Some(body) = skeleton.bone(BoneIndex::Body) else {
        return 0.;
    };
    let matrix = crate::mc_model::quat_to_mat4(body.rotation);
    matrix[8].atan2(matrix[10]).to_degrees()
}
