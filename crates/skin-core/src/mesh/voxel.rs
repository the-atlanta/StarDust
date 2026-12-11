//! Объёмный overlay: каждый непрозрачный тексель внешнего слоя получает
//! боковые стенки до базовой поверхности, и волосы/куртка перестают быть
//! плоской плёнкой. Лицевая грань - уже существующая ячейка слоя.

use super::weights::{weights, Bind};
use super::{Mesh, Quad, Vertex};
use crate::math::{self, V3};
use crate::rig::Rig;
use crate::skin::Skin;

pub(super) struct Face {
    /// Первая вершина сетки грани (cols+1 в строке).
    pub base: u32,
    pub cols: usize,
    pub rows: usize,
    pub rect: [f32; 4],
    pub normal: V3,
    pub depth: f32,
}

pub(super) fn walls(mesh: &mut Mesh, rig: &Rig, skin: &Skin, bind: &Bind, face: &Face) {
    let step = face.cols as u32 + 1;
    let at = |col: usize, row: usize| face.base + row as u32 * step + col as u32;
    let uv = |mesh: &Mesh, col: usize, row: usize| {
        let (a, b) = (mesh.vertices[at(col, row) as usize].uv, mesh.vertices[at(col + 1, row + 1) as usize].uv);
        [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.]
    };
    let solid = |mesh: &Mesh, col: usize, row: usize| {
        let [u, v] = uv(mesh, col, row);
        skin.alpha(u, v) > 0
    };
    for row in 0..face.rows {
        for col in 0..face.cols {
            if !solid(mesh, col, row) {
                continue;
            }
            // (сосед, ребро ячейки в вершинах сетки)
            let sides = [
                (col.checked_sub(1).map(|c| (c, row)), [(col, row), (col, row + 1)]),
                ((col + 1 < face.cols).then_some((col + 1, row)), [(col + 1, row), (col + 1, row + 1)]),
                (row.checked_sub(1).map(|r| (col, r)), [(col, row), (col + 1, row)]),
                ((row + 1 < face.rows).then_some((col, row + 1)), [(col, row + 1), (col + 1, row + 1)]),
            ];
            let center = [at(col, row), at(col + 1, row + 1)]
                .map(|i| mesh.vertices[i as usize].rest);
            let center = math::lerp(center[0], center[1], 0.5);
            for (neighbor, edge) in sides {
                if neighbor.is_some_and(|(c, r)| solid(mesh, c, r)) {
                    continue;
                }
                let texel = uv(mesh, col, row);
                let outer = edge.map(|(c, r)| mesh.vertices[at(c, r) as usize].rest);
                let inner = outer.map(|p| math::sub(p, math::scale(face.normal, face.depth)));
                let first = mesh.vertices.len() as u32;
                for rest in [outer[0], outer[1], inner[1], inner[0]] {
                    let (bones, blend) = weights(rig, bind, rest);
                    mesh.vertices.push(Vertex { rest, uv: texel, bones, blend });
                }
                // Нормаль стенки - в плоскости грани, наружу от ячейки.
                let middle = math::lerp(outer[0], outer[1], 0.5);
                let normal = math::norm(math::sub(middle, center));
                mesh.quads.push(Quad {
                    v: [first, first + 1, first + 2, first + 3],
                    rect: face.rect,
                    outer: true,
                    normal,
                });
            }
        }
    }
}
