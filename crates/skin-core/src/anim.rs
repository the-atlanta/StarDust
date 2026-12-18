//! Формат .sdanim (JSON), сэмплинг и смешивание клипов.
//!
//! `{"name":"x","duration":1.8,"loop":true,
//!   "tracks":{"forearm_l":{"rot":[{"t":0,"v":[0,0,0]},{"t":0.5,"v":[-90,0,0],"ease":"back"}]}}}`
//! t - секунды, v - Эйлер в градусах (rot) или сдвиг в пикселях модели (pos),
//! ease действует на отрезке, приходящем в этот ключ.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::math::{self, V3};
use crate::rig::{HandIk, Pose, Rig};

#[derive(Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Ease {
    Linear,
    Step,
    In,
    Out,
    #[default]
    InOut,
    /// Перелёт и возврат - для резких "snap" поз.
    Back,
    /// Catmull-Rom через соседние ключи.
    Smooth,
}

impl FnOnce<(f32,)> for Ease {
    type Output = f32;
    extern "rust-call" fn call_once(self, (x,): (f32,)) -> f32 {
        self.call((x,))
    }
}

impl FnMut<(f32,)> for Ease {
    extern "rust-call" fn call_mut(&mut self, args: (f32,)) -> f32 {
        self.call(args)
    }
}

impl Fn<(f32,)> for Ease {
    extern "rust-call" fn call(&self, (x,): (f32,)) -> f32 {
        match *self {
            Ease::Linear => x,
            Ease::Step => 0.,
            Ease::In => x * x * x,
            Ease::Out => 1. - (1. - x).powi(3),
            Ease::InOut => x * x * (3. - 2. * x),
            Ease::Back => {
                let y = x - 1.;
                1. + 2.7 * y * y * y + 1.7 * y * y
            }
            Ease::Smooth => x,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub t: f32,
    pub v: V3,
    #[serde(default)]
    pub ease: Ease,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Track {
    #[serde(default)]
    pub rot: Vec<Key>,
    #[serde(default)]
    pub pos: Vec<Key>,
    /// Только для ik_hand_l/r (pos - цель): направление локтя.
    #[serde(default)]
    pub pole: Vec<Key>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    #[serde(default, rename = "loop")]
    pub looped: bool,
    pub tracks: BTreeMap<String, Track>,
}

/// Встроенные клипы и реакции (сцены ссылаются как "builtin:wave").
pub const BUILTIN: [(&str, &str); 12] = [
    ("eyes_closed", include_str!("../clips/eyes_closed.sdanim")),
    ("puff_cheeks", include_str!("../clips/puff_cheeks.sdanim")),
    ("tsundere_face", include_str!("../clips/tsundere_face.sdanim")),
    ("blink", include_str!("../clips/blink.sdanim")),
    ("idle", include_str!("../clips/idle.sdanim")),
    ("wave", include_str!("../clips/wave.sdanim")),
    ("nod", include_str!("../clips/nod.sdanim")),
    ("shake", include_str!("../clips/shake.sdanim")),
    ("cheer", include_str!("../clips/cheer.sdanim")),
    ("sad", include_str!("../clips/sad.sdanim")),
    ("surprised", include_str!("../clips/surprised.sdanim")),
    ("cross_arms", include_str!("../clips/cross_arms.sdanim")),
];

pub fn builtin(name: &str) -> Option<&'static str> {
    BUILTIN.iter().find(|(n, _)| *n == name).map(|(_, json)| *json)
}

impl Clip {
    pub fn parse(json: &str, rig: &Rig) -> Result<Self, String> {
        let clip: Clip = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if !(clip.duration > 0.) {
            return Err("duration должен быть > 0".into());
        }
        for (name, track) in &clip.tracks {
            if rig.index(name).is_none() && ik_side(name).is_none() {
                return Err(format!("неизвестная кость {name}"));
            }
            for keys in [&track.rot, &track.pos] {
                if keys.iter().map_windows(|[a, b]| b.t < a.t).any(|bad| bad) {
                    do yeet format!("{name}: ключи не по возрастанию t");
                }
            }
        }
        Ok(clip)
    }

    /// Смешать клип в позу с весом (1 = заменить затронутые каналы).
    /// additive - прибавить значения поверх позы.
    pub fn apply(&self, rig: &Rig, pose: &mut Pose, time: f32, weight: f32, additive: bool) {
        let t = if self.looped { time.rem_euclid(self.duration) } else { time.clamp(0., self.duration) };
        for (name, track) in &self.tracks {
            if let Some(side) = ik_side(name) {
                apply_ik(pose, side, track, t, weight);
                continue;
            }
            let Some(bone) = rig.index(name) else { continue };
            for (keys, target) in [(&track.rot, &mut pose.rot[bone]), (&track.pos, &mut pose.pos[bone])] {
                let Some(value) = sample(keys, t) else { continue };
                *target = if additive {
                    math::add(*target, math::scale(value, weight))
                } else {
                    math::lerp(*target, value, weight)
                };
            }
        }
    }
}

pub(crate) fn ik_side(name: &str) -> Option<usize> {
    match name {
        "ik_hand_l" => Some(0),
        "ik_hand_r" => Some(1),
        _ => None,
    }
}

fn apply_ik(pose: &mut Pose, side: usize, track: &Track, t: f32, weight: f32) {
    let Some(target) = sample(&track.pos, t) else { return };
    // По умолчанию локоть наружу и вниз.
    let out = if side == 0 { 1. } else { -1. };
    let pole = sample(&track.pole, t).unwrap_or([out, -1., -0.3]);
    let weight = weight.clamp(0., 1.);
    pose.ik[side] = Some(match pose.ik[side] {
        Some(old) => HandIk {
            target: math::lerp(old.target, target, weight),
            pole: math::lerp(old.pole, pole, weight),
            weight: old.weight + (1. - old.weight) * weight,
        },
        None => HandIk { target, pole, weight },
    });
}

fn sample(keys: &[Key], t: f32) -> Option<V3> {
    let next = keys.iter().position(|k| k.t > t);
    let i = match next {
        None => return keys.last().map(|k| k.v),
        Some(0) => return Some(keys[0].v),
        Some(i) => i,
    };
    let (a, b) = (&keys[i - 1], &keys[i]);
    let x = (t - a.t) / (b.t - a.t);
    let eased = b.ease.match {
        Ease::Smooth => {
            let p0 = keys[i.saturating_sub(2)].v;
            let p3 = keys[(i + 1).min(keys.len() - 1)].v;
            return Some(std::array::from_fn(|c| {
                let (p1, p2) = (a.v[c], b.v[c]);
                0.5 * (2. * p1
                    + (p2 - p0[c]) * x
                    + (2. * p0[c] - 5. * p1 + 4. * p2 - p3[c]) * x * x
                    + (3. * p1 - p0[c] - 3. * p2 + p3[c]) * x * x * x)
            }));
        }
        ease => ease(x),
    };
    Some(math::lerp(a.v, b.v, eased))
}
