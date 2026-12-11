use super::*;

/// Применить сконвертированный трек к скелету в момент `time` (0..1).
pub fn apply_track(skeleton: &mut Skeleton, track: &ConvertedTrack, time: f32) {
    let sample = track
        .samples
        .iter()
        .find(|(t, ..)| *t >= time)
        .or(track.samples.last());
    if let Some(&(_, rotation, position)) = sample {
        if let Some(bone) = skeleton.bone_mut(track.bone_index) {
            bone.rotation = rotation;
            bone.position_offset = position;
        }
    }
}

// ── SkinViewer3D.tsx: startHeroShowThenIdle ─────────────────────


/// Трек из запечённых сэмплов (bake 120fps): линейные ключи между кадрами.
pub(crate) fn animation_track(track: &ConvertedTrack) -> AnimationTrack {
    let keyframes = track
        .samples
        .iter()
        .map(|&(time, rotation, position)| {
            let mut keyframe = Keyframe::new(time);
            keyframe.rotation = Some(rotation);
            keyframe.position = Some(position);
            keyframe
        })
        .collect();
    AnimationTrack {
        bone_index: track.bone_index,
        keyframes,
    }
}

pub fn show_animation(variant: ModelVariant) -> Animation {
    let tracks = convert_blockbench_animation(variant, SHOW_SOURCE, 1.0, false);
    Animation {
        name: "show".into(),
        duration: 1.0,
        looped: false,
        tracks: tracks.iter().map(animation_track).collect(),
    }
}

pub fn idle_animation(variant: ModelVariant) -> Animation {
    let tracks = convert_blockbench_animation(variant, IDLE_SOURCE, IDLE_DURATION, true);
    Animation {
        name: "idle".into(),
        duration: IDLE_DURATION,
        // BB_IDLE в оригинале: loop: false (one-shot раз в минуту, не фон).
        looped: false,
        tracks: tracks.iter().map(animation_track).collect(),
    }
}

/// Спокойный фон hero-экрана из оригинала (`hero_idle_placeholder` в
/// SkinViewer3D.tsx): только дыхание рук ±1.5°, голова/тело не тронуты,
/// поза фронтальная. Длительность 6с, loop; ключи нормализованы 0..1.
pub fn hero_idle_placeholder_animation() -> Animation {
    let arm_track = |bone_index: BoneIndex, peak_z_degrees: f32| {
        let mut key = |time: f32, z_degrees: f32, easing: crate::mc_animation::EasingFn| {
            let mut keyframe = Keyframe::new(time);
            keyframe.rotation = Some(crate::mc_model::quat_from_euler(
                0.,
                0.,
                crate::mc_model::deg_to_rad(z_degrees),
            ));
            keyframe.easing = easing;
            keyframe
        };
        AnimationTrack {
            bone_index,
            keyframes: vec![
                key(0., 0., crate::mc_animation::ease_in_out_sine),
                key(0.5, peak_z_degrees, crate::mc_animation::ease_in_out_sine),
                key(1., 0., crate::mc_animation::ease_in_out_sine),
            ],
        }
    };
    Animation {
        name: "hero_idle_placeholder".into(),
        duration: 6.,
        looped: true,
        tracks: vec![
            arm_track(BoneIndex::RightArm, -1.5),
            arm_track(BoneIndex::LeftArm, 1.5),
        ],
    }
}
