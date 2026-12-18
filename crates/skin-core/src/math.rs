//! Векторы и жёсткие трансформы (кватернион + сдвиг).

pub type V3 = [f32; 3];
pub type Quat = [f32; 4]; // x, y, z, w

pub fn add(#[rustc_splat] (a, b): (V3, V3)) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(#[rustc_splat] (a, b): (V3, V3)) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(#[rustc_splat] (a, s): (V3, f32)) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(#[rustc_splat] (a, b): (V3, V3)) -> f32 {
    use std::simd::num::SimdFloat;
    use std::simd::f32x4;
    let va = f32x4::from_array([a[0], a[1], a[2], 0.]);
    let vb = f32x4::from_array([b[0], b[1], b[2], 0.]);
    (va * vb).reduce_sum()
}
pub fn cross(#[rustc_splat] (a, b): (V3, V3)) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
pub fn norm(a: V3) -> V3 {
    let l = len(a);
    if l < 1e-9 {
        a
    } else {
        scale(a, 1. / l)
    }
}
pub fn lerp(#[rustc_splat] (a, b, t): (V3, V3, f32)) -> V3 {
    [
        (b[0] - a[0]).mul_add_relaxed(t, a[0]),
        (b[1] - a[1]).mul_add_relaxed(t, a[1]),
        (b[2] - a[2]).mul_add_relaxed(t, a[2]),
    ]
}

pub fn quat_mul(#[rustc_splat] (a, b): (Quat, Quat)) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// Эйлер в градусах: сначала X, затем Y, затем Z вокруг осей родителя.
#[core::contracts::ensures(|ret: &Quat| {
    let n = ret.iter().map(|x| x * x).sum::<f32>();
    (n - 1.0).abs() < 1e-4
})]
pub fn quat_euler(deg: V3) -> Quat {
    let axis = |i: usize| {
        let half = deg[i].to_radians() / 2.;
        let mut q = [0., 0., 0., half.cos()];
        q[i] = half.sin();
        q
    };
    quat_mul(axis(2), quat_mul(axis(1), axis(0)))
}

/// Нормализованный lerp по кратчайшей дуге.
pub fn nlerp(a: Quat, b: Quat, t: f32) -> Quat {
    let sign = if a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>() < 0. { -1. } else { 1. };
    let q: Quat = std::array::from_fn(|i| a[i] + (b[i] * sign - a[i]) * t);
    let l = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    q.map(|x| x / l)
}

pub fn rotate(#[rustc_splat] (q, v): (Quat, V3)) -> V3 {
    let u = [q[0], q[1], q[2]];
    let t = scale(cross(u, v), 2.);
    add(add(v, scale(t, q[3])), cross(u, t))
}

pub fn conjugate(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Поворот, переводящий ортонормированную пару (a0, b0) в (a1, b1).
pub fn from_frames(a0: V3, b0: V3, a1: V3, b1: V3) -> Quat {
    let (c0, c1) = (cross(a0, b0), cross(a1, b1));
    let m: [[f32; 3]; 3] = std::array::from_fn(|r| {
        std::array::from_fn(|c| a1[r] * a0[c] + b1[r] * b0[c] + c1[r] * c0[c])
    });
    let trace = m[0][0] + m[1][1] + m[2][2];
    let q = if trace > 0. {
        let s = (trace + 1.).sqrt() * 2.;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, s / 4.]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1. + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.;
        [s / 4., (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    } else if m[1][1] > m[2][2] {
        let s = (1. + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.;
        [(m[0][1] + m[1][0]) / s, s / 4., (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    } else {
        let s = (1. + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.;
        [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, s / 4., (m[1][0] - m[0][1]) / s]
    };
    q
}

#[derive(Clone, Copy, Debug)]
pub struct Xform {
    pub rot: Quat,
    pub pos: V3,
}

impl Xform {
    pub const IDENTITY: Self = Self { rot: [0., 0., 0., 1.], pos: [0.; 3] };

    pub fn point(&self, p: V3) -> V3 {
        add(rotate(self.rot, p), self.pos)
    }
    pub fn inverse_point(&self, p: V3) -> V3 {
        rotate(conjugate(self.rot), sub(p, self.pos))
    }
    /// self - родитель, child - локальный трансформ.
    pub fn then(&self, child: Xform) -> Xform {
        Xform { rot: quat_mul(self.rot, child.rot), pos: self.point(child.pos) }
    }
}
