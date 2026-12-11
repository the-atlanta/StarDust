use super::*;

pub(crate) fn rest(index: BoneIndex) -> Vec3 {
    match index {
        BoneIndex::Body | BoneIndex::Head => [0., 24., 0.],
        BoneIndex::RightArm => [-6., 24., 0.],
        BoneIndex::LeftArm => [6., 24., 0.],
        BoneIndex::RightLeg => [-2., 12., 0.],
        BoneIndex::LeftLeg => [2., 12., 0.],
        _ => [0., 0., 0.],
    }
}

pub(crate) fn pivot(index: BoneIndex) -> Vec3 {
    match index {
        BoneIndex::Body | BoneIndex::Head => [0., 24., 0.],
        BoneIndex::RightArm => [-5., 22., 0.],
        BoneIndex::LeftArm => [5., 22., 0.],
        BoneIndex::RightLeg => [-2.39975, 0.05103, 0.87075],
        BoneIndex::LeftLeg => [2.3094, 0.00366, 0.],
        _ => [0., 0., 0.],
    }
}

pub(crate) fn model_rest(variant: ModelVariant, index: BoneIndex) -> Vec3 {
    let mut rest = rest(index);
    if variant == ModelVariant::Slim {
        match index {
            BoneIndex::RightArm => rest = [-5.5, 24., 0.],
            BoneIndex::LeftArm => rest = [5.5, 24., 0.],
            _ => {}
        }
    }
    rest
}

pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `mirror(p) = [-x, y, -z]` (animations.ts:40).
pub(crate) fn mirror(p: Vec3) -> Vec3 {
    [-p[0], p[1], -p[2]]
}

/// `quatInvert` из lib math.
pub(crate) fn quat_invert(q: Quat) -> Quat {
    let dot = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if dot == 0. {
        return [0., 0., 0., 0.];
    }
    let inv = 1. / dot;
    [-q[0] * inv, -q[1] * inv, -q[2] * inv, q[3] * inv]
}

/// `rotate(q, v) = (q · [v,0] · q⁻¹).xyz` (animations.ts:25-28).
pub(crate) fn rotate(q: Quat, v: Vec3) -> Vec3 {
    let r = quat_multiply(quat_multiply(q, [v[0], v[1], v[2], 0.]), quat_invert(q));
    [r[0], r[1], r[2]]
}

/// Канал из таблицы (time, x, y, z) - все ключи catmullrom, как BB_IDLE.
pub(crate) fn channel(points: &[(f32, f32, f32, f32)]) -> Vec<ChannelKey> {
    points
        .iter()
        .map(|&(time, x, y, z)| {
            ChannelKey::new(time, [x, y, z], [x, y, z], Interpolation::CatmullRom)
        })
        .collect()
}

/// Rotation-каналы show: bezier-handles = значения ключей (не нули).
/// Иначе cubic-bezier с абсолютными нулевыми handles просаживает pitch
/// головы с -15° до ~-4° в середине удержания (TS-bake так и делает,
/// но по фидбэку Ромы оригинал держит наклон константой и поднимает
/// голову только в конце, 0.79с -> 1.0с). Позиционные каналы этот
/// фикс не затрагивает (golden RA/pos без изменений).
pub(crate) fn show_rotation_channel(points: &[(f32, f32, f32, f32)]) -> Vec<ChannelKey> {
    points
        .iter()
        .map(|&(time, x, y, z)| {
            let mut key = ChannelKey::new(time, [x, y, z], [x, y, z], Interpolation::Bezier);
            key.bezier_right = Some([x, y, z]);
            key.bezier_left = Some([x, y, z]);
            key.bezier_right_time = Some([time + 0.1; 3]);
            key.bezier_left_time = Some([time - 0.1; 3]);
            key
        })
        .collect()
}

/// Ключи с `showBezier()`: bezier_right/left по нулям, времена time±0.1.
pub(crate) fn show_channel(points: &[(f32, f32, f32, f32)]) -> Vec<ChannelKey> {
    points
        .iter()
        .map(|&(time, x, y, z)| {
            let mut key = ChannelKey::new(time, [x, y, z], [x, y, z], Interpolation::Bezier);
            key.bezier_right = Some([0., 0., 0.]);
            key.bezier_left = Some([0., 0., 0.]);
            key.bezier_right_time = Some([time + 0.1; 3]);
            key.bezier_left_time = Some([time - 0.1; 3]);
            key
        })
        .collect()
}
