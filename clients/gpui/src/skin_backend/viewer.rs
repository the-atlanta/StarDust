use super::*;

impl Viewer {
    pub fn new(backend: Backend, variant: mc_model::ModelVariant) -> Self {
        let now = Instant::now();
        Self {
            backend,
            yaw: BASE_YAW,
            phi: 90.,
            distance: 50.,
            velocity: 0.,
            dragging: false,
            drag_anchor_x: 0.,
            drag_anchor_y: 0.,
            show_started: now,
            show_played: false,
            wave_started: None,
            crouched: false,
            last_interaction: now,
            last_tick: now,
            animation_started: now,
            last_click: None,
            float_clock: 0.,
            paused_state: false,
            frozen_phase: 0.,
            sequence: HeroSequence::new(variant, 1),
            last_tick_yaw: BASE_YAW,
        }
    }

    /// Продвинуть часы: инерция после drag, парение, завершение анимаций.
    /// В паузе (простой >3с или окно не в фокусе) время не идёт.
    pub fn tick(&mut self, now: Instant, focused: bool, idle_timeout: Duration) {
        let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;
        self.paused_state = self.paused(now, focused, idle_timeout);
        if self.paused_state {
            return;
        }
        self.float_clock += dt;
        self.sequence.update(dt);

        // Инерция: затухание ~e^-4t, как мягкое доворачивание в оригинале.
        if !self.dragging && self.velocity.abs() > 0.5 {
            self.yaw = (self.yaw + self.velocity * dt)
                .clamp(BASE_YAW - YAW_RANGE, BASE_YAW + YAW_RANGE);
            self.velocity *= (-dt * 4.).exp();
        } else if !self.dragging {
            self.velocity = 0.;
        }

        if !self.show_played && now.duration_since(self.show_started) > Duration::from_millis(800) {
            self.show_played = true;
        }
        if let Some(started) = self.wave_started {
            if now.duration_since(started) > Duration::from_millis(1000) {
                self.wave_started = None;
            }
        }
        // Долёт плаща от доворота: скорость изменения yaw (drag+инерция).
        let turn_velocity = (self.yaw - self.last_tick_yaw) / dt.max(1e-4);
        self.last_tick_yaw = self.yaw;
        self.sequence.note_turn(turn_velocity);
        self.frozen_phase = self.phase(now);
    }

    /// `skinFloat 5s`: вертикальное парение в пикселях.
    pub fn float_offset(&self) -> f32 {
        -6. * crate::motion::ping_pong_eased((self.float_clock / 5.) % 1.)
    }

    /// Скин анимируется всегда (решение владелицы): visibility-гейт снят -
    /// ни потеря фокуса/скрытое окно, ни простой больше не морозит кадр.
    /// Параметры сохранены для совместимости вызовов, семантика - всегда false.
    pub fn paused(&self, _now: Instant, _focused: bool, _idle_timeout: Duration) -> bool {
        false
    }

    pub fn on_drag_start(&mut self, x: f32, y: f32, now: Instant) {
        self.dragging = true;
        self.drag_anchor_x = x;
        self.drag_anchor_y = y;
        self.velocity = 0.;
        self.last_interaction = now;
    }

    /// Драг как в OrbitControls.ts:183-184: `theta -= dx * rotateScale`,
    /// `phi -= dy * rotateScale`, rotateScale = 0.005 рад/px (0.2865°/px).
    pub fn on_drag_move(&mut self, x: f32, y: f32, now: Instant) {
        if !self.dragging {
            return;
        }
        const ROTATE_SCALE_DEG: f32 = 0.005 * 180. / std::f32::consts::PI;
        let dx = x - self.drag_anchor_x;
        let dy = y - self.drag_anchor_y;
        self.drag_anchor_x = x;
        self.drag_anchor_y = y;
        let previous = self.yaw;
        self.yaw = (self.yaw - dx * ROTATE_SCALE_DEG)
            .clamp(BASE_YAW - YAW_RANGE, BASE_YAW + YAW_RANGE);
        // OrbitControls clamps phi в [minPolarAngle 10°, maxPolarAngle 170°].
        self.phi = (self.phi - dy * ROTATE_SCALE_DEG).clamp(10., 170.);
        self.velocity = (self.yaw - previous) / 0.016;
        self.last_interaction = now;
    }

    /// Колесо как в OrbitControls.ts:212-213: `delta = deltaY > 0 ? 1.1 : 0.9`,
    /// `distance = clamp(distance * delta^zoomSpeed, 20, 200)`.
    pub fn on_scroll(&mut self, delta_y: f32, now: Instant) {
        let factor = if delta_y > 0. { 1.1 } else { 0.9 };
        self.distance = (self.distance * factor).clamp(20., 200.);
        self.last_interaction = now;
    }

    pub fn on_drag_end(&mut self, now: Instant) {
        self.dragging = false;
        self.last_interaction = now;
    }

    /// Двойной клик по модели: присед.
    pub fn toggle_crouch(&mut self, now: Instant) {
        self.crouched = !self.crouched;
        self.last_interaction = now;
    }

    /// Play перешёл в Running: мах рукой на секунду.
    pub fn wave(&mut self, now: Instant) {
        self.wave_started = Some(now);
        self.last_interaction = now;
    }

    /// Двойной клик (400мс) - для пасхалки с приседом.
    pub fn register_click(&mut self, now: Instant) -> bool {
        let double = self
            .last_click
            .map(|last| now.duration_since(last) < Duration::from_millis(400))
            .unwrap_or(false);
        self.last_click = if double { None } else { Some(now) };
        double
    }

    /// Текущая анимация: wave > crouch > show > idle.
    pub fn animation(&self, _now: Instant) -> AnimationKind {
        if self.wave_started.is_some() {
            return AnimationKind::Wave;
        }
        if self.crouched {
            return AnimationKind::Crouch;
        }
        if !self.show_played {
            return AnimationKind::Show;
        }
        AnimationKind::Idle
    }
}
