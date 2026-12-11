//! Риг игрока (83 кости). Все rest-повороты нулевые, поэтому локальные оси
//! каждой кости в rest-позе совпадают с мировыми.

mod bones;
mod ik;

pub use ik::HandIk;

use crate::math::{self, Quat, Xform, V3};

pub struct Bone {
    pub name: &'static str,
    pub parent: usize,
    /// Положение сустава в rest-позе (мировые координаты модели).
    pub joint: V3,
    /// Корректирующая кость: сама берёт половину поворота этой (локоть,
    /// колено, дельта) и сглаживает сгиб.
    pub half_of: Option<usize>,
}

pub struct Rig {
    pub bones: Vec<Bone>,
    pub slim: bool,
}

/// Поза: локальный поворот (Эйлер, градусы) и сдвиг каждой кости, плюс
/// цели рук для IK [левая, правая].
#[derive(Clone)]
pub struct Pose {
    pub rot: Vec<V3>,
    pub pos: Vec<V3>,
    pub ik: [Option<HandIk>; 2],
}

impl Rig {
    pub fn index(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    /// Индекс заведомо существующей кости.
    pub fn bone(&self, name: &str) -> usize {
        self.index(name).unwrap_or_else(|| panic!("нет кости {name}"))
    }

    pub fn rest_pose(&self) -> Pose {
        Pose { rot: vec![[0.; 3]; self.bones.len()], pos: vec![[0.; 3]; self.bones.len()], ik: [None; 2] }
    }

    /// Мировые трансформы: переводят точку из rest-позы в позу.
    pub fn skin_matrices(&self, pose: &Pose, actor: Xform) -> Vec<Xform> {
        let mut rot: Vec<Quat> = pose.rot.iter().map(|&r| math::quat_euler(r)).collect();
        let mut pos = pose.pos.clone();
        self.solve_hands(pose, &mut rot);
        for (i, bone) in self.bones.iter().enumerate() {
            if let Some(source) = bone.half_of {
                rot[i] = math::quat_mul(math::nlerp(Xform::IDENTITY.rot, rot[source], 0.5), rot[i]);
            }
        }
        // Румянец едет вместе с надутой щекой.
        for side in ["l", "r"] {
            let (blush, puff) = (self.bone(&format!("blush_{side}")), self.bone(&format!("blush_puff_{side}")));
            pos[puff] = math::add(math::add(pos[puff], pos[blush]), pos[self.bone(&format!("cheek_{side}"))]);
        }
        let mut world: Vec<Xform> = Vec::with_capacity(self.bones.len());
        for (i, bone) in self.bones.iter().enumerate() {
            let (parent, origin) = if i == 0 {
                (actor, [0.; 3])
            } else {
                (world[bone.parent], self.bones[bone.parent].joint)
            };
            let local = Xform { rot: rot[i], pos: math::add(math::sub(bone.joint, origin), pos[i]) };
            world.push(parent.then(local));
        }
        world
            .iter()
            .zip(&self.bones)
            .map(|(w, bone)| Xform { rot: w.rot, pos: math::sub(w.pos, math::rotate(w.rot, bone.joint)) })
            .collect()
    }
}
