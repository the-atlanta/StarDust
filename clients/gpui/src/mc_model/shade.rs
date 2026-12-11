use super::*;

/// `u_ambientIntensity` / `u_diffuseIntensity` из `RenderState.ts:62-63`.
pub const AMBIENT_INTENSITY: f32 = 0.6;
pub const DIFFUSE_INTENSITY: f32 = 0.4;

/// `RenderState.ts:112-120`: направление света = normalize(cameraPosition - cameraTarget).
/// Для дефолтной камеры @daidr ([0,16,50] → [0,16,0]) это +Z.
pub fn light_direction(camera_position: Vec3, camera_target: Vec3) -> Vec3 {
    let d = [
        camera_position[0] - camera_target[0],
        camera_position[1] - camera_target[1],
        camera_position[2] - camera_target[2],
    ];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len == 0. {
        return [0., 0., 0.];
    }
    [d[0] / len, d[1] / len, d[2] / len]
}

pub(crate) fn normalize(v: Vec3) -> Vec3 {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0. {
        v
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// `fragColor = texColor.rgb * light`, `light = ambient + diffuse * max(dot(n, l), 0)`.
pub fn shade(normal: Vec3, light: Vec3) -> f32 {
    let n = normalize(normal);
    let ndotl = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.);
    AMBIENT_INTENSITY + DIFFUSE_INTENSITY * ndotl
}

// ── old_source/launcher/src/animations.ts: поза из Blockbench ────

/// `rotation(p)` - дословно: Blockbench ZYX, базис рендерера повёрнут
/// на 180° вокруг Y, поэтому X и Z инвертируются.
pub fn blockbench_rotation(p: Vec3) -> Quat {
    let [x, y, z] = [deg_to_rad(-p[0]) / 2., deg_to_rad(p[1]) / 2., deg_to_rad(-p[2]) / 2.];
    let (sx, cx) = (x.sin(), x.cos());
    let (sy, cy) = (y.sin(), y.cos());
    let (sz, cz) = (z.sin(), z.cos());
    [
        sx * cy * cz - cx * sy * sz,
        cx * sy * cz + sx * cy * sz,
        cx * cy * sz - sx * sy * cz,
        cx * cy * cz + sx * sy * sz,
    ]
}

/// `sampleCurve(points, time)` - catmull-rom по 3 компонентам, дословно.
/// `points` - (time, x, y, z).
pub fn sample_curve(points: &[(f32, f32, f32, f32)], time: f32) -> Vec3 {
    if points.is_empty() {
        return [0., 0., 0.];
    }
    if time <= points[0].0 {
        return [points[0].1, points[0].2, points[0].3];
    }
    let last = points[points.len() - 1];
    if time >= last.0 {
        return [last.1, last.2, last.3];
    }
    let i = points
        .iter()
        .position(|p| p.0 >= time)
        .map(|index| index as isize - 1)
        .unwrap_or(0)
        .max(0) as usize;
    let pick = |index: isize| -> (f32, f32, f32, f32) {
        let clamped = index.clamp(0, points.len() as isize - 1) as usize;
        points[clamped]
    };
    let a = pick(i as isize - 1);
    let b = points[i];
    let c = points[i + 1];
    let d = pick(i as isize + 2);
    let t = (time - b.0) / (c.0 - b.0);
    let axis = |k: usize| {
        let a = [a.1, a.2, a.3][k];
        let b = [b.1, b.2, b.3][k];
        let c = [c.1, c.2, c.3][k];
        let d = [d.1, d.2, d.3][k];
        0.5 * (2. * b + (-a + c) * t + (2. * a - 5. * b + 4. * c - d) * t * t + (-a + 3. * b - 3. * c + d) * t * t * t)
    };
    [axis(0), axis(1), axis(2)]
}
