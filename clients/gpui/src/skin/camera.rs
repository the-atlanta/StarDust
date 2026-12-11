use super::*;

/// Орбитальная камера 1:1 как у @daidr/minecraft-skin-renderer:
/// `core/camera/Camera.ts` - position [0,16,50], target [0,16,0], up +Y,
/// `mat4Perspective(fov, aspect, .1, 1000)`; SkinViewer3D передаёт fov 55.
pub(crate) struct Camera {
    /// Горизонтальный угол орбиты (theta), радианы.
    pub(crate) theta: f32,
    /// Полярный угол (phi), радианы; π/2 - камера на уровне цели.
    pub(crate) phi: f32,
    pub(crate) distance: f32,
    pub(crate) fov: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// Сдвиг вверх в долях высоты кадра (парение).
    pub(crate) lift: f32,
}

impl Camera {
    pub(crate) fn target() -> [f32; 3] {
        [0., 16., 0.]
    }

    pub(crate) fn position(&self) -> [f32; 3] {
        let target = Self::target();
        [
            target[0] + self.distance * self.phi.sin() * self.theta.sin(),
            target[1] + self.distance * self.phi.cos(),
            target[2] + self.distance * self.phi.sin() * self.theta.cos(),
        ]
    }

    /// Clip-координаты (perspective · lookAt) для GPU: reverse-Z, near = 1,
    /// поэтому depth = 1/w и точность не теряется на копланарных частях.
    pub(crate) fn clip(&self, p: [f32; 3]) -> [f32; 4] {
        let target = Self::target();
        let position = self.position();
        let norm = |v: [f32; 3]| {
            let len = dot(v, v).sqrt();
            [v[0] / len, v[1] / len, v[2] / len]
        };
        let cross = |a: [f32; 3], b: [f32; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let z = norm(std::array::from_fn(|i| position[i] - target[i]));
        let x = norm(cross([0., 1., 0.], z));
        let y = cross(z, x);
        let d: [f32; 3] = std::array::from_fn(|i| p[i] - position[i]);
        let f = 1. / (self.fov.to_radians() / 2.).tan();
        let aspect = self.width / self.height;
        let w = -dot(z, d);
        [f / aspect * dot(x, d), f * dot(y, d) + 2. * self.lift * w, 1., w]
    }

    /// Проекция точки через точные матрицы либы (perspective · lookAt).
    pub(crate) fn project(&self, p: [f32; 3]) -> (f32, f32) {
        let [x, y, _, w] = self.clip(p);
        if w.abs() < 1e-6 {
            return (f32::NAN, f32::NAN);
        }
        ((x / w + 1.) * 0.5 * self.width, (1. - y / w) * 0.5 * self.height)
    }

    /// Глубина вдоль оси взгляда (для painter's algorithm).
    pub(crate) fn depth(&self, p: [f32; 3]) -> f32 {
        let position = self.position();
        let target = Self::target();
        let z = [
            position[0] - target[0],
            position[1] - target[1],
            position[2] - target[2],
        ];
        let len = (z[0] * z[0] + z[1] * z[1] + z[2] * z[2]).sqrt();
        let z = [z[0] / len, z[1] / len, z[2] / len];
        let d = [p[0] - position[0], p[1] - position[1], p[2] - position[2]];
        -(d[0] * z[0] + d[1] * z[1] + d[2] * z[2])
    }
}

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Записывает поворот кости через `quatFromEuler` (порядок XYZ, радианы).
pub(crate) fn set_bone_rotation(skeleton: &mut mc_model::Skeleton, index: mc_model::BoneIndex, x: f32, y: f32, z: f32) {
    if let Some(bone) = skeleton.bone_mut(index) {
        bone.rotation = mc_model::quat_from_euler(
            mc_model::deg_to_rad(x),
            mc_model::deg_to_rad(y),
            mc_model::deg_to_rad(z),
        );
    }
}

/// Поза из наших полей в дословный скелет либы.
pub(crate) fn apply_pose(skeleton: &mut mc_model::Skeleton, pose: Pose) {
    use mc_model::BoneIndex;
    set_bone_rotation(skeleton, BoneIndex::Head, pose.head_pitch, pose.head_yaw, 0.);
    set_bone_rotation(skeleton, BoneIndex::Body, pose.body_x, pose.body_yaw, 0.);
    set_bone_rotation(skeleton, BoneIndex::RightArm, pose.arm_right_x, 0., pose.arm_right_z);
    set_bone_rotation(skeleton, BoneIndex::LeftArm, pose.arm_left_x, 0., pose.arm_left_z);
    set_bone_rotation(skeleton, BoneIndex::RightLeg, pose.leg_right_x, 0., 0.);
    set_bone_rotation(skeleton, BoneIndex::LeftLeg, pose.leg_left_x, 0., 0.);
    if let Some(body) = skeleton.bone_mut(BoneIndex::Body) {
        body.position_offset = [0., pose.bob - pose.crouch * 2., 0.];
    }
}
