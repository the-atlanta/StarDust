//! Меш с плавным скиннингом: каждая часть - бокс, грани разбиты по текселям
//! (по высоте вдвое мельче), вершины взвешены между соседними костями. UV не
//! режется на сегменты, поэтому на сгибах нет дыр и швов.

mod face;
mod fingers;
mod parts;
mod voxel;
mod weights;

use crate::math::{self, V3, Xform};
use crate::rig::Rig;
use crate::skin::Skin;

#[derive(Clone, Copy)]
pub struct Vertex {
    pub rest: V3,
    /// UV в текселях.
    pub uv: [f32; 2],
    pub bones: [usize; 2],
    /// Вес второй кости.
    pub blend: f32,
}

/// Одна ячейка грани (4 вершины по кругу).
#[derive(Clone, Copy)]
pub struct Quad {
    pub v: [u32; 4],
    /// Прямоугольник грани в текстуре: u0, v0, u1, v1.
    pub rect: [f32; 4],
    pub outer: bool,
    /// Внешняя нормаль грани в rest-позе.
    pub normal: V3,
}

#[derive(Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub quads: Vec<Quad>,
}

impl Mesh {
    /// fingers - пальцы по запросу сцены; включает их и разметка скина.
    pub fn player(rig: &Rig, skin: &Skin, fingers: bool) -> Self {
        let fingers = fingers || skin.markup.as_ref().is_some_and(|m| m.fingers);
        let mut mesh = Mesh::default();
        let mut list = parts::parts(rig.slim, skin.legacy);
        if fingers {
            let rects = skin.markup.as_ref().and_then(|m| m.finger_rects.as_ref());
            list = fingers::with_fingers(rig, list, rects);
        }
        for part in &list {
            // Толщина слоя: шляпа 0.5, остальное 0.25.
            let depth = if part.inflate >= 0.5 { 0.5 } else { 0.25 };
            mesh.add(rig, skin, part, depth, fingers);
        }
        mesh.add_face(rig, skin);
        mesh
    }

    /// Позиции вершин в позе (linear blend skinning).
    pub fn posed(&self, matrices: &[Xform]) -> Vec<V3> {
        self.vertices
            .iter()
            .map(|v| {
                let a = matrices[v.bones[0]].point(v.rest);
                if v.blend <= 0. {
                    a
                } else {
                    math::lerp(a, matrices[v.bones[1]].point(v.rest), v.blend)
                }
            })
            .collect()
    }
}
