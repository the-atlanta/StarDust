//! Подвижное лицо по разметке: веки, брови, рот, щёки - квады перед гранью
//! головы на своих костях. Без разметки ничего не добавляется. Пока поза не
//! двигает кости лица, голова выглядит как обычно.

use super::{Mesh, Quad, Vertex};
use crate::markup::{palette, Cheek, Face};
use crate::rig::Rig;
use crate::skin::Skin;

/// Грань головы стоит на z=4.01; слои лица чуть впереди, спрятанные - внутри.
const COVER: f32 = 4.022;
const FRONT: f32 = 4.032;
const HIDDEN: f32 = 3.88;
const GRID: u32 = 8;

fn texel(p: [f32; 2]) -> [f32; 4] {
    [p[0], p[1], 1., 1.]
}

impl Mesh {
    pub(super) fn add_face(&mut self, rig: &Rig, skin: &Skin) {
        let Some(face) = skin.markup.as_ref().and_then(|m| m.face.as_ref()) else { return };
        let colors = palette(face);
        let color = |c: Option<[u8; 3]>| c.and_then(|c| colors.iter().position(|x| *x == c)).map(|i| texel([i as f32, 0.]));
        self.cheeks(rig, face, &color);
        for (side, eye) in [("l", face.eye_l), ("r", face.eye_r)] {
            let Some(eye) = eye else { continue };
            // Веко: цвет кожи на месте глаза, моргание = сдвиг +z.
            let [u, v, w, h] = eye.rect;
            let bone = format!("eyelid_{side}");
            self.plate(rig, &bone, [u - 0.04, v - 0.04, w + 0.08, h + 0.08], texel(eye.cover), HIDDEN);
            if let Some(lash) = color(face.lash) {
                self.plate(rig, &bone, [u, v + h * 0.4, w, 0.4], lash, HIDDEN + 0.008);
            }
        }
        for (name, feature) in [("brow_l", face.brow_l), ("brow_r", face.brow_r), ("mouth", face.mouth)] {
            let Some(feature) = feature else { continue };
            self.plate(rig, "head", feature.rect, texel(feature.cover), COVER);
            self.plate(rig, name, feature.rect, feature.rect, FRONT);
            if let Some(inside) = feature.inside {
                self.plate(rig, "mouth_open", feature.rect, texel(inside), HIDDEN);
            }
        }
        if let (Some(pout), Some(paint)) = (face.pout, color(face.pout.map(|p| p.paint))) {
            self.plate(rig, "pout", pout.rect, paint, HIDDEN);
        }
    }

    /// Щека - сетка, спрятанная внутри головы; веса колоколом, поэтому сдвиг
    /// кости cheek выдавливает круглый купол, а края остаются внутри.
    fn cheeks(&mut self, rig: &Rig, face: &Face, color: &dyn Fn(Option<[u8; 3]>) -> Option<[f32; 4]>) {
        for (side, cheek) in [("l", face.cheek_l), ("r", face.cheek_r)] {
            let Some(Cheek { rect, cover, blush }) = cheek else { continue };
            let head = rig.bone("head");
            let puff = rig.bone(&format!("cheek_{side}"));
            self.dome([head, puff], rect, rect, texel(cover), HIDDEN);
            if let Some(blush_color) = color(blush) {
                // Румянец - меньший участок того же купола, спрятан до blush +z.
                let [u, v, w, h] = rect;
                let bones = [rig.bone(&format!("blush_{side}")), rig.bone(&format!("blush_puff_{side}"))];
                self.dome(bones, rect, [u + w * 0.25, v + h * 0.4, w * 0.5, h * 0.25], blush_color, HIDDEN);
            }
        }
    }

    /// shape - купол, по которому считаются веса; at - рисуемый участок.
    fn dome(&mut self, bones: [usize; 2], shape: [f32; 4], at: [f32; 4], uv: [f32; 4], z: f32) {
        let first = self.vertices.len() as u32;
        for row in 0..=GRID {
            for col in 0..=GRID {
                let (s, t) = (col as f32 / GRID as f32, row as f32 / GRID as f32);
                let along = |i: usize, p: f32| (std::f32::consts::PI * ((p - shape[i]) / shape[i + 2]).clamp(0., 1.)).sin();
                let bell = along(0, at[0] + s * at[2]) * along(1, at[1] + t * at[3]);
                self.vertices.push(Vertex {
                    rest: [at[0] - 12. + s * at[2], 40. - at[1] - t * at[3], z],
                    uv: [uv[0] + s * uv[2], uv[1] + t * uv[3]],
                    bones,
                    blend: bell.max(0.).sqrt(),
                });
            }
        }
        let rect = [uv[0], uv[1], uv[0] + uv[2], uv[1] + uv[3]];
        let step = GRID + 1;
        for row in 0..GRID {
            for col in 0..GRID {
                let a = first + row * step + col;
                self.quads.push(Quad { v: [a, a + 1, a + step + 1, a + step], rect, outer: false, normal: [0., 0., 1.] });
            }
        }
    }

    /// at - место на передней грани (текстура головы, 8..16), uv - что рисовать.
    fn plate(&mut self, rig: &Rig, bone: &str, at: [f32; 4], uv: [f32; 4], z: f32) {
        let bone = rig.bone(bone);
        let (x, y) = (at[0] - 12., 40. - at[1]);
        let (w, h) = (at[2], at[3]);
        let first = self.vertices.len() as u32;
        for (dx, dy) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
            self.vertices.push(Vertex {
                rest: [x + dx * w, y - dy * h, z],
                uv: [uv[0] + dx * uv[2], uv[1] + dy * uv[3]],
                bones: [bone; 2],
                blend: 0.,
            });
        }
        self.quads.push(Quad {
            v: [first, first + 1, first + 2, first + 3],
            rect: [uv[0], uv[1], uv[0] + uv[2], uv[1] + uv[3]],
            outer: false,
            normal: [0., 0., 1.],
        });
    }
}
