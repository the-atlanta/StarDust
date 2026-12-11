//! Грани скелета -> вершинный буфер.

use crate::skin::{Camera, FaceQuad};

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Vertex {
    clip: [f32; 4],
    texel: [f32; 2],
    rect: [f32; 4],
    shade: f32,
    flags: u32,
}

/// Два треугольника на грань; дальние грани первыми (нужно полупрозрачным).
pub(super) fn vertices(quads: &[FaceQuad], camera: &Camera) -> Vec<Vertex> {
    let mut order: Vec<&FaceQuad> = quads.iter().collect();
    order.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    let mut out = Vec::with_capacity(order.len() * 6);
    for quad in order {
        let uv = quad.uv;
        let rect = [uv.u1.min(uv.u2), uv.v1.min(uv.v2), uv.u1.max(uv.u2), uv.v1.max(uv.v2)];
        if rect[2] - rect[0] < 0.5 || rect[3] - rect[1] < 0.5 {
            continue;
        }
        let corner = |s: f32, t: f32| {
            let point = std::array::from_fn(|i| quad.origin[i] + quad.du[i] * s + quad.dv[i] * t);
            Vertex {
                clip: camera.clip(point),
                // t=0 внизу текстуры, как в программном пути.
                texel: [
                    rect[0] + (rect[2] - rect[0]) * s,
                    rect[1] + (rect[3] - rect[1]) * (1. - t),
                ],
                rect,
                shade: quad.shade,
                flags: quad.outer as u32 | if quad.cape { 3 } else { 0 },
            }
        };
        let c = [corner(0., 0.), corner(1., 0.), corner(1., 1.), corner(0., 1.)];
        out.extend_from_slice(&[c[0], c[1], c[2], c[0], c[2], c[3]]);
    }
    out
}

pub(super) fn bytes(vertices: &[Vertex]) -> &[u8] {
    // SAFETY: Vertex - repr(C) из f32/u32 без паддинга.
    unsafe { std::slice::from_raw_parts(vertices.as_ptr().cast(), std::mem::size_of_val(vertices)) }
}
