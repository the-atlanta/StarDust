use super::*;

pub type EasingFn = fn(f32) -> f32;

pub fn linear(t: f32) -> f32 {
    t
}
pub fn ease_in_quad(t: f32) -> f32 {
    t * t
}
pub fn ease_out_quad(t: f32) -> f32 {
    t * (2. - t)
}
pub fn ease_in_out_quad(t: f32) -> f32 {
    if t < 0.5 {
        2. * t * t
    } else {
        -1. + (4. - 2. * t) * t
    }
}
pub fn ease_in_cubic(t: f32) -> f32 {
    t * t * t
}
pub fn ease_out_cubic(t: f32) -> f32 {
    let t1 = t - 1.;
    t1 * t1 * t1 + 1.
}
pub fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4. * t * t * t
    } else {
        (t - 1.) * (2. * t - 2.) * (2. * t - 2.) + 1.
    }
}
pub fn ease_in_sine(t: f32) -> f32 {
    1. - (t * std::f32::consts::PI / 2.).cos()
}
pub fn ease_out_sine(t: f32) -> f32 {
    (t * std::f32::consts::PI / 2.).sin()
}
pub fn ease_in_out_sine(t: f32) -> f32 {
    -((std::f32::consts::PI * t).cos() - 1.) / 2.
}
pub fn sine_wave(t: f32) -> f32 {
    (t * std::f32::consts::PI * 2.).sin()
}
pub fn half_sine(t: f32) -> f32 {
    (t * std::f32::consts::PI).sin()
}
pub fn bounce(t: f32) -> f32 {
    if t < 1. / 2.75 {
        7.5625 * t * t
    } else if t < 2. / 2.75 {
        let t2 = t - 1.5 / 2.75;
        7.5625 * t2 * t2 + 0.75
    } else if t < 2.5 / 2.75 {
        let t2 = t - 2.25 / 2.75;
        7.5625 * t2 * t2 + 0.9375
    } else {
        let t2 = t - 2.625 / 2.75;
        7.5625 * t2 * t2 + 0.984375
    }
}
pub fn elastic(t: f32) -> f32 {
    if t == 0. || t == 1. {
        return t;
    }
    let p = 0.3;
    let s = p / 4.;
    (2f32).powf(-10. * t) * (((t - s) * (2. * std::f32::consts::PI)) / p).sin() + 1.
}

// ── core/math ────────────────────────────────────────────────────

/// `quatSlerpMut` - дословно.
pub fn quat_slerp(a: Quat, b: Quat, t: f32) -> Quat {
    let (ax, ay, az, aw) = (a[0], a[1], a[2], a[3]);
    let (mut bx, mut by, mut bz, mut bw) = (b[0], b[1], b[2], b[3]);
    let mut cosom = ax * bx + ay * by + az * bz + aw * bw;
    if cosom < 0. {
        cosom = -cosom;
        bx = -bx;
        by = -by;
        bz = -bz;
        bw = -bw;
    }
    let (scale0, scale1);
    if 1. - cosom > 0.000_001 {
        let omega = cosom.acos();
        let sinom = omega.sin();
        scale0 = ((1. - t) * omega).sin() / sinom;
        scale1 = (t * omega).sin() / sinom;
    } else {
        scale0 = 1. - t;
        scale1 = t;
    }
    [
        scale0 * ax + scale1 * bx,
        scale0 * ay + scale1 * by,
        scale0 * az + scale1 * bz,
        scale0 * aw + scale1 * bw,
    ]
}

/// `vec3LerpMut` - дословно.
pub fn vec3_lerp(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

// ── src/animation/types.ts ─────────────────────────────────────
