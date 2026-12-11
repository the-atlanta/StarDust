use super::*;

pub fn deg_to_rad(degrees: f32) -> f32 {
    degrees * (std::f32::consts::PI / 180.)
}

// ── core/math/quat.ts ─────────────────────────────────────────────

pub fn quat_identity() -> Quat {
    [0., 0., 0., 1.]
}

/// `quatFromEuler(x, y, z)` - порядок XYZ, радианы.
pub fn quat_from_euler(x: f32, y: f32, z: f32) -> Quat {
    let half_x = x / 2.;
    let half_y = y / 2.;
    let half_z = z / 2.;

    let sx = half_x.sin();
    let cx = half_x.cos();
    let sy = half_y.sin();
    let cy = half_y.cos();
    let sz = half_z.sin();
    let cz = half_z.cos();

    [
        sx * cy * cz + cx * sy * sz,
        cx * sy * cz - sx * cy * sz,
        cx * cy * sz + sx * sy * cz,
        cx * cy * cz - sx * sy * sz,
    ]
}

/// `quatMultiplyMut(out, a, b)` - произведение Гамельтона a·b.
pub fn quat_multiply(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// `quatToMat4Mut` - кватернион в матрицу поворота.
pub fn quat_to_mat4(q: Quat) -> Mat4 {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let x2 = x + x;
    let y2 = y + y;
    let z2 = z + z;
    let xx = x * x2;
    let yx = y * x2;
    let yy = y * y2;
    let zx = z * x2;
    let zy = z * y2;
    let zz = z * z2;
    let wx = w * x2;
    let wy = w * y2;
    let wz = w * z2;

    let mut out = [0f32; 16];
    out[0] = 1. - yy - zz;
    out[1] = yx + wz;
    out[2] = zx - wy;
    out[4] = yx - wz;
    out[5] = 1. - xx - zz;
    out[6] = zy + wx;
    out[8] = zx + wy;
    out[9] = zy - wx;
    out[10] = 1. - xx - yy;
    out[15] = 1.;
    out
}

// ── core/math/mat4.ts ────────────────────────────────────────────

pub fn mat4_identity() -> Mat4 {
    let mut out = [0f32; 16];
    out[0] = 1.;
    out[5] = 1.;
    out[10] = 1.;
    out[15] = 1.;
    out
}

/// `mat4MultiplyMut(out, a, b)` - ВНИМАНИЕ: в терминах кода это `out = b·a`.
/// Дословный перенос цикла сохранён.
pub fn mat4_multiply(a: Mat4, b: Mat4) -> Mat4 {
    let mut out = [0f32; 16];
    let mut i = 0;
    while i < 16 {
        let b0 = b[i];
        let b1 = b[i + 1];
        let b2 = b[i + 2];
        let b3 = b[i + 3];
        out[i] = b0 * a[0] + b1 * a[4] + b2 * a[8] + b3 * a[12];
        out[i + 1] = b0 * a[1] + b1 * a[5] + b2 * a[9] + b3 * a[13];
        out[i + 2] = b0 * a[2] + b1 * a[6] + b2 * a[10] + b3 * a[14];
        out[i + 3] = b0 * a[3] + b1 * a[7] + b2 * a[11] + b3 * a[15];
        i += 4;
    }
    out
}

/// `mat4TranslateMut(out, m, v)` - трансляция в готовую матрицу.
pub fn mat4_translate(m: Mat4, v: Vec3) -> Mat4 {
    let mut out = m;
    for i in 0..4 {
        out[12 + i] = m[i] * v[0] + m[4 + i] * v[1] + m[8 + i] * v[2] + m[12 + i];
    }
    out
}

/// `mat4PerspectiveMut(out, fovY, aspect, near, far)`.
pub fn mat4_perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1. / (fov_y / 2.).tan();
    let nf = 1. / (near - far);
    let mut out = [0f32; 16];
    out[0] = f / aspect;
    out[5] = f;
    out[10] = (far + near) * nf;
    out[11] = -1.;
    out[14] = 2. * far * near * nf;
    out
}

/// `mat4LookAtMut(out, eye, center, up)`.
pub fn mat4_look_at(eye: Vec3, center: Vec3, up: Vec3) -> Mat4 {
    let mut z0 = eye[0] - center[0];
    let mut z1 = eye[1] - center[1];
    let mut z2 = eye[2] - center[2];
    let mut len = z0 * z0 + z1 * z1 + z2 * z2;
    if len > 0. {
        len = 1. / len.sqrt();
        z0 *= len;
        z1 *= len;
        z2 *= len;
    }
    let mut y0 = up[1] * z2 - up[2] * z1;
    let mut y1 = up[2] * z0 - up[0] * z2;
    let mut y2 = up[0] * z1 - up[1] * z0;
    len = y0 * y0 + y1 * y1 + y2 * y2;
    if len > 0. {
        len = 1. / len.sqrt();
        y0 *= len;
        y1 *= len;
        y2 *= len;
    }
    let w0 = z1 * y2 - z2 * y1;
    let w1 = z2 * y0 - z0 * y2;
    let w2 = z0 * y1 - z1 * y0;

    let mut out = [0f32; 16];
    out[0] = y0;
    out[1] = w0;
    out[2] = z0;
    out[3] = 0.;
    out[4] = y1;
    out[5] = w1;
    out[6] = z1;
    out[7] = 0.;
    out[8] = y2;
    out[9] = w2;
    out[10] = z2;
    out[11] = 0.;
    out[12] = -(y0 * eye[0] + y1 * eye[1] + y2 * eye[2]);
    out[13] = -(w0 * eye[0] + w1 * eye[1] + w2 * eye[2]);
    out[14] = -(z0 * eye[0] + z1 * eye[1] + z2 * eye[2]);
    out[15] = 1.;
    out
}

/// Точка через матрицу (column-major, vec4 с w=1).
pub fn mat4_transform_point(m: &Mat4, p: Vec3) -> [f32; 4] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
        m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
    ]
}

/// Вектор через верхнюю 3×3 матрицу (нормали).
pub fn mat4_transform_vector(m: &Mat4, v: Vec3) -> Vec3 {
    [
        m[0] * v[0] + m[4] * v[1] + m[8] * v[2],
        m[1] * v[0] + m[5] * v[1] + m[9] * v[2],
        m[2] * v[0] + m[6] * v[1] + m[10] * v[2],
    ]
}

// ── src/model/types.ts ──────────────────────────────────────────
