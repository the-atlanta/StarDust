//! Аналитический двухзвенный IK руки: цель - центр кисти, pole - куда смотрит
//! локоть. Координаты цели - rest-пространство груди (upper_chest), то есть
//! цель едет вместе с торсом.

use super::{Pose, Rig};
use crate::math::{self, Quat, V3};

#[derive(Clone, Copy, Debug)]
pub struct HandIk {
    pub target: V3,
    pub pole: V3,
    /// 0 - чистый FK, 1 - полностью IK.
    pub weight: f32,
}

/// Плечо→локоть и локоть→центр кисти.
const UPPER: f32 = 4.;
const LOWER: f32 = 5.;

impl Rig {
    pub(super) fn solve_hands(&self, pose: &Pose, rot: &mut [Quat]) {
        for (side, ik) in ["l", "r"].into_iter().zip(pose.ik) {
            let Some(ik) = ik else { continue };
            let clavicle = self.bone(&format!("clavicle_{side}"));
            let upper = self.bone(&format!("upperarm_{side}"));
            let forearm = self.bone(&format!("forearm_{side}"));
            // Цель - в пространство ключицы.
            let origin = math::add(self.bones[clavicle].joint, pose.pos[clavicle]);
            let local = math::rotate(math::conjugate(rot[clavicle]), math::sub(ik.target, origin));
            let shoulder = math::sub(self.bones[upper].joint, self.bones[clavicle].joint);
            let to = math::sub(local, shoulder);
            let distance = math::len(to).clamp(LOWER - UPPER + 0.05, UPPER + LOWER - 0.001);
            let aim = math::norm(to);
            // Локоть: угол между плечом и направлением на цель.
            let cos = ((UPPER * UPPER + distance * distance - LOWER * LOWER) / (2. * UPPER * distance)).clamp(-1., 1.);
            let perpendicular = |v: V3, axis: V3| math::norm(math::sub(v, math::scale(axis, math::dot(v, axis))));
            let side_dir = perpendicular(ik.pole, aim);
            let elbow = math::add(math::scale(aim, cos), math::scale(side_dir, (1. - cos * cos).sqrt()));
            let hand = math::scale(math::sub(math::scale(aim, distance), math::scale(elbow, UPPER)), 1. / LOWER);
            // В rest кость смотрит вниз, а локоть - назад.
            let (down, back) = ([0., -1., 0.], [0., 0., -1.]);
            let upper_pole = perpendicular(ik.pole, elbow);
            let upper_rot = math::from_frames(down, back, elbow, upper_pole);
            let lower = math::norm(hand);
            let lower_rot = math::from_frames(down, back, lower, perpendicular(upper_pole, lower));
            let forearm_local = math::quat_mul(math::conjugate(upper_rot), lower_rot);
            rot[upper] = math::nlerp(rot[upper], upper_rot, ik.weight);
            rot[forearm] = math::nlerp(rot[forearm], forearm_local, ik.weight);
        }
    }
}
