//! Боксы частей тела, их развёртка и разбиение на ячейки.

use super::weights::{weights, Bind};
use super::{Mesh, Quad, Vertex};
use crate::math::V3;
use crate::rig::Rig;
use crate::skin::Skin;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Head,
    Hat,
    Torso,
    Arm(bool),
    Leg(bool),
}

/// Кусок родительского бокса: геометрия и соответствующий ему кроп развёртки.
#[derive(Clone, Copy)]
pub(super) struct Cut {
    pub lo: V3,
    pub hi: V3,
    /// Сдвиг геометрии (большой палец выносится из бокса руки).
    pub shift: V3,
    /// Жёсткая привязка к одной кости (пальцы).
    pub bone: Option<usize>,
    /// Щель между соседними пальцами по z.
    pub gap: f32,
    /// Участок текстуры из разметки вместо кропа развёртки руки.
    pub texture: Option<[f32; 4]>,
}

#[derive(Clone, Copy)]
pub(super) struct Part {
    pub kind: Kind,
    pub min: V3,
    pub size: V3,
    pub uv: [f32; 2],
    pub inflate: f32,
    pub outer: bool,
    /// Legacy: левая конечность = зеркало правой.
    pub mirror: bool,
    pub cut: Option<Cut>,
}

pub(super) fn parts(slim: bool, legacy: bool) -> Vec<Part> {
    let arm = if slim { 3. } else { 4. };
    let mut out = Vec::new();
    // (kind, min, size, uv base, uv overlay, микро-раздув против z-fighting)
    let list: [(Kind, V3, V3, [f32; 2], [f32; 2], f32); 6] = [
        (Kind::Head, [-4., 24., -4.], [8., 8., 8.], [0., 0.], [32., 0.], 0.01),
        (Kind::Torso, [-4., 12., -2.], [8., 12., 4.], [16., 16.], [16., 32.], 0.),
        (Kind::Arm(false), [-4. - arm, 12., -2.], [arm, 12., 4.], [40., 16.], [40., 32.], 0.006),
        (Kind::Arm(true), [4., 12., -2.], [arm, 12., 4.], [32., 48.], [48., 48.], 0.008),
        (Kind::Leg(false), [-4., 0., -2.], [4., 12., 4.], [0., 16.], [0., 32.], 0.002),
        (Kind::Leg(true), [0., 0., -2.], [4., 12., 4.], [16., 48.], [0., 48.], 0.004),
    ];
    for (kind, min, size, uv, over, bias) in list {
        let left = matches!(kind, Kind::Arm(true) | Kind::Leg(true));
        let mirror = legacy && left;
        let uv = match (mirror, kind) {
            (true, Kind::Arm(_)) => [40., 16.],
            (true, _) => [0., 16.],
            _ => uv,
        };
        out.push(Part { kind, min, size, uv, inflate: bias, outer: false, mirror, cut: None });
        // Legacy знает только шляпу.
        if !legacy || kind == Kind::Head {
            let (kind, grow) = if kind == Kind::Head { (Kind::Hat, 0.5) } else { (kind, 0.25) };
            out.push(Part { kind, min, size, uv: over, inflate: grow + bias, outer: true, mirror: false, cut: None });
        }
    }
    out
}

impl Mesh {
    /// depth - толщина объёмного слоя; fingers - режим руки с пальцами.
    pub(super) fn add(&mut self, rig: &Rig, skin: &Skin, part: &Part, depth: f32, fingers: bool) {
        let [w, h, d] = part.size;
        let [u, v] = part.uv;
        let max: V3 = std::array::from_fn(|i| part.min[i] + part.size[i]);
        let cut = part.cut.unwrap_or(Cut { lo: part.min, hi: max, shift: [0.; 3], bone: None, gap: 0., texture: None });
        // Раздув только на гранях, совпадающих с границей родителя.
        let grow = |inner: bool| if inner { 0. } else { part.inflate };
        let lo: V3 = std::array::from_fn(|i| {
            cut.lo[i] + cut.shift[i] - grow(cut.lo[i] != part.min[i]) + if i == 2 { cut.gap } else { 0. }
        });
        let hi: V3 = std::array::from_fn(|i| {
            cut.hi[i] + cut.shift[i] + grow(cut.hi[i] != max[i]) - if i == 2 { cut.gap } else { 0. }
        });
        let bind = Bind { kind: part.kind, bone: cut.bone, fingers };
        // Грань: угол (верх-лево снаружи), ось u, ось v, ячеек по u/v, rect UV.
        let mut faces = [
            ([lo[0], hi[1], hi[2]], 0, 1, w, h, [u + d, v + d]),          // front +Z
            ([hi[0], hi[1], lo[2]], 0, 1, w, h, [u + 2. * d + w, v + d]), // back -Z
            ([lo[0], hi[1], lo[2]], 2, 1, d, h, [u, v + d]),              // right -X
            ([hi[0], hi[1], hi[2]], 2, 1, d, h, [u + d + w, v + d]),      // left +X
            ([lo[0], hi[1], lo[2]], 0, 2, w, d, [u + d, v]),              // top
            ([lo[0], lo[1], hi[2]], 0, 2, w, d, [u + d + w, v]),          // bottom
        ];
        // Верх отрезанного куска (пальцы) берёт торец ладони, а не плечо.
        if cut.hi[1] != max[1] {
            faces[4].5 = faces[5].5;
        }
        // Зеркальная конечность берёт боковые развёртки накрест.
        if part.mirror {
            let right = faces[2].5;
            faces[2].5 = faces[3].5;
            faces[3].5 = right;
        }
        for (index, (corner, axis_u, axis_v, _, _, mut origin)) in faces.into_iter().enumerate() {
            // Куда растут u и v в пространстве модели.
            let sign_u = [1., -1., 1., -1., 1., 1.][index];
            let sign_v = if index == 4 { 1. } else { -1. };
            let normal: V3 = [[0., 0., 1.], [0., 0., -1.], [-1., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., -1., 0.]][index];
            // Кроп развёртки под вырезанный кусок.
            let offset = |axis: usize, sign: f32| {
                if sign > 0. { cut.lo[axis] - part.min[axis] } else { max[axis] - cut.hi[axis] }
            };
            origin[0] += offset(axis_u, sign_u);
            origin[1] += offset(axis_v, sign_v);
            let cells_u = cut.hi[axis_u] - cut.lo[axis_u];
            let cells_v = cut.hi[axis_v] - cut.lo[axis_v];
            let rows = if axis_v == 1 { cells_v as usize * 2 } else { cells_v as usize };
            let cols = cells_u as usize;
            // Где брать тексели и какой участок: кроп грани или rect разметки.
            let [tex_u, tex_v, tex_w, tex_h] = cut.texture.unwrap_or([origin[0], origin[1], cells_u, cells_v]);
            let base = self.vertices.len() as u32;
            for row in 0..=rows {
                for col in 0..=cols {
                    let (s, t) = (col as f32 / cols as f32, row as f32 / rows as f32);
                    let mut rest = corner;
                    rest[axis_u] += sign_u * s * (hi[axis_u] - lo[axis_u]);
                    rest[axis_v] += sign_v * t * (hi[axis_v] - lo[axis_v]);
                    let tu = if part.mirror { 1. - s } else { s };
                    let (bones, blend) = weights(rig, &bind, rest);
                    self.vertices.push(Vertex {
                        rest,
                        uv: [tex_u + tu * tex_w, tex_v + t * tex_h],
                        bones,
                        blend,
                    });
                }
            }
            let rect = [tex_u, tex_v, tex_u + tex_w, tex_v + tex_h];
            let step = cols as u32 + 1;
            if part.outer {
                super::voxel::walls(self, rig, skin, &bind, &super::voxel::Face { base, cols, rows, rect, normal, depth });
            }
            for row in 0..rows as u32 {
                for col in 0..cols as u32 {
                    let a = base + row * step + col;
                    self.quads.push(Quad { v: [a, a + 1, a + step + 1, a + step], rect, outer: part.outer, normal });
                }
            }
        }
    }
}
