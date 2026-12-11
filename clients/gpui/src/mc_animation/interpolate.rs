use super::*;

/// Бинарный поиск: индекс последнего кадра с time <= target.
pub(crate) fn binary_search_keyframe(keyframes: &[Keyframe], time: f32) -> usize {
    let high = keyframes.len() - 1;
    if time <= keyframes[0].time {
        return 0;
    }
    if time >= keyframes[high].time {
        return high;
    }
    let (mut low, mut high) = (0usize, high);
    while low < high {
        let mid = (low + high + 1) >> 1;
        if keyframes[mid].time <= time {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}

/// `interpolateKeyframes` - дословно (slerp/lerp + amplitude).
pub(crate) fn interpolate_keyframes(
    keyframes: &[Keyframe],
    normalized_time: f32,
    amplitude: f32,
) -> InterpolationResult {
    let mut result = InterpolationResult::default();
    if keyframes.is_empty() {
        return result;
    }
    let scale = |rotation: Quat| -> Quat {
        if amplitude != 1.0 {
            quat_slerp(quat_identity(), rotation, amplitude)
        } else {
            rotation
        }
    };
    let scale_pos = |position: Vec3| -> Vec3 {
        if amplitude != 1.0 {
            vec3_lerp([0., 0., 0.], position, amplitude)
        } else {
            position
        }
    };

    if keyframes.len() == 1 {
        let kf = &keyframes[0];
        result.rotation = kf.rotation.map(scale);
        result.position = kf.position.map(scale_pos);
        return result;
    }

    let prev_index = binary_search_keyframe(keyframes, normalized_time);
    let prev = &keyframes[prev_index];
    if prev_index >= keyframes.len() - 1 {
        result.rotation = prev.rotation.map(scale);
        result.position = prev.position.map(scale_pos);
        return result;
    }
    let next = &keyframes[prev_index + 1];

    let segment_duration = next.time - prev.time;
    let local_t = if segment_duration > 0. {
        (normalized_time - prev.time) / segment_duration
    } else {
        0.
    };
    let eased_t = (next.easing)(local_t);

    if let (Some(prev_rot), Some(next_rot)) = (prev.rotation, next.rotation) {
        let mut rotation = quat_slerp(prev_rot, next_rot, eased_t);
        if amplitude != 1.0 {
            rotation = quat_slerp(quat_identity(), rotation, amplitude);
        }
        result.rotation = Some(rotation);
    }
    if let (Some(prev_pos), Some(next_pos)) = (prev.position, next.position) {
        let mut position = vec3_lerp(prev_pos, next_pos, eased_t);
        if amplitude != 1.0 {
            position = vec3_lerp([0., 0., 0.], position, amplitude);
        }
        result.position = Some(position);
    }
    result
}
