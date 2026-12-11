use super::*;

impl AnimationController {
    pub fn new(skeleton: Skeleton) -> Self {
        Self {
            skeleton,
            current: None,
        }
    }

    pub fn is_playing(&self) -> bool {
        self.current.as_ref().map(|s| s.play_state) == Some(PlayState::Playing)
    }

    pub fn is_paused(&self) -> bool {
        self.current.as_ref().map(|s| s.play_state) == Some(PlayState::Paused)
    }

    pub fn is_finished(&self) -> bool {
        self.current.as_ref().map(|s| s.play_state) == Some(PlayState::Stopped)
    }

    pub fn current_animation(&self) -> Option<&str> {
        self.current.as_ref().map(|s| s.animation.name.as_str())
    }

    pub fn progress(&self) -> f32 {
        match &self.current {
            None => 0.,
            Some(state) => (state.time % state.animation.duration) / state.animation.duration,
        }
    }

    /// `play(name, config)`: сбрасывает скелет и запускает анимацию.
    pub fn play(&mut self, animation: Animation, config: AnimationConfig) {
        self.reset_skeleton();
        self.current = Some(AnimationState {
            animation,
            config: AnimationConfig {
                speed: Some(config.speed.unwrap_or(1.0)),
                amplitude: Some(config.amplitude.unwrap_or(1.0)),
            },
            time: 0.,
            play_state: PlayState::Playing,
        });
    }

    pub fn pause(&mut self) {
        if let Some(state) = &mut self.current {
            if state.play_state == PlayState::Playing {
                state.play_state = PlayState::Paused;
            }
        }
    }

    pub fn resume(&mut self) {
        if let Some(state) = &mut self.current {
            if state.play_state == PlayState::Paused {
                state.play_state = PlayState::Playing;
            }
        }
    }

    pub fn stop(&mut self) {
        self.current = None;
        self.reset_skeleton();
    }

    pub fn set_speed(&mut self, speed: f32) {
        if let Some(state) = &mut self.current {
            state.config.speed = Some(speed);
        }
    }

    pub fn set_amplitude(&mut self, amplitude: f32) {
        if let Some(state) = &mut self.current {
            state.config.amplitude = Some(amplitude);
        }
    }

    /// `updateAnimationController(controller, deltaTime)` - дословно.
    pub fn update(&mut self, delta_time: f32) {
        let Some(state) = &mut self.current else { return };
        if state.play_state != PlayState::Playing {
            return;
        }
        state.time += delta_time * state.config.speed.unwrap_or(1.0);
        if state.animation.looped {
            state.time %= state.animation.duration;
        } else if state.time >= state.animation.duration {
            state.time = state.animation.duration;
            state.play_state = PlayState::Stopped;
        }
        let normalized_time = state.time / state.animation.duration;
        let amplitude = state.config.amplitude.unwrap_or(1.0);
        for track in &state.animation.tracks {
            let result = interpolate_keyframes(&track.keyframes, normalized_time, amplitude);
            if let Some(rotation) = result.rotation {
                if let Some(bone) = self.skeleton.bone_mut(track.bone_index) {
                    bone.rotation = rotation;
                }
            }
            if let Some(position) = result.position {
                if let Some(bone) = self.skeleton.bone_mut(track.bone_index) {
                    bone.position_offset = position;
                }
            }
        }
    }

    /// `resetSkeleton` из PlayerModel.ts (включая rest-поворот крыльев).
    pub(crate) fn reset_skeleton(&mut self) {
        let variant = self.skeleton.variant;
        self.skeleton = crate::mc_model::create_player_skeleton(variant);
    }
}

// ── old_source/launcher/src/animations.ts: sample() каналов ─────
