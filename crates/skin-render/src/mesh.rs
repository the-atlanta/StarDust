//! Поза -> вершины GPU (тело и плащ).

use skin_core::cloth::{Cloth, COLS, ROWS};
use skin_core::math::{self, V3};
use skin_core::mesh::Mesh;

use crate::Camera;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    clip: [f32; 4],
    texel: [f32; 2],
    rect: [f32; 4],
    shade: f32,
    flags: u32,
}

pub(crate) struct Builder<'a> {
    pub camera: &'a Camera,
    pub aspect: f32,
    pub out: Vec<Vertex>,
}

impl Builder<'_> {
    /// Ячейка: 4 угла по кругу. Затенение - как в оригинале (свет от камеры),
    /// нормаль берётся по обеим сторонам, поэтому порядок обхода не важен.
    fn quad(&mut self, p: [V3; 4], uv: [[f32; 2]; 4], rect: [f32; 4], flags: u32, normal: V3) {
        let lambert = math::dot(math::norm(normal), self.camera.direction()).max(0.);
        let shade = 0.6 + 0.4 * lambert;
        let v: [Vertex; 4] = std::array::from_fn(|i| Vertex {
            clip: self.camera.clip(p[i], self.aspect),
            texel: uv[i],
            rect,
            shade,
            flags,
        });
        self.out.extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
    }

    pub fn body(&mut self, mesh: &Mesh, posed: &[V3], scale: f32) {
        for quad in &mesh.quads {
            let p = quad.v.map(|i| posed[i as usize]);
            let uv = quad.v.map(|i| mesh.vertices[i as usize].uv.map(|c| c * scale));
            let rest = quad.v.map(|i| mesh.vertices[i as usize].rest);
            let mut normal = math::cross(math::sub(p[2], p[0]), math::sub(p[3], p[1]));
            let rest_normal = math::cross(math::sub(rest[2], rest[0]), math::sub(rest[3], rest[1]));
            if math::dot(rest_normal, quad.normal) < 0. {
                normal = math::scale(normal, -1.);
            }
            self.quad(p, uv, quad.rect.map(|c| c * scale), u32::from(quad.outer), normal);
        }
    }

    /// Тонкая плита: наружная сторона (1,1)-(11,17), внутренняя (12,1)-(22,17).
    pub fn cape(&mut self, cloth: &Cloth) {
        let node = |c: usize, r: usize| cloth.nodes[r * COLS + c];
        let normal_at = |c: usize, r: usize| {
            let dx = math::sub(node((c + 1).min(COLS - 1), r), node(c.saturating_sub(1), r));
            let dy = math::sub(node(c, (r + 1).min(ROWS - 1)), node(c, r.saturating_sub(1)));
            math::norm(math::cross(dy, dx)) // в покое смотрит в +Z (к телу)
        };
        for r in 0..ROWS - 1 {
            for c in 0..COLS - 1 {
                let corners = [(c, r), (c + 1, r), (c + 1, r + 1), (c, r + 1)];
                for (side, rect) in [(0.2f32, [12., 1., 22., 17.]), (-0.2, [1., 1., 11., 17.])] {
                    let p = corners.map(|(c, r)| math::add(node(c, r), math::scale(normal_at(c, r), side)));
                    let uv = corners.map(|(c, r)| {
                        let u = if side > 0. { 12. + c as f32 } else { 11. - c as f32 };
                        [u, 1. + r as f32]
                    });
                    self.quad(p, uv, rect, 3, math::scale(normal_at(c, r), side));
                }
            }
        }
    }
}
