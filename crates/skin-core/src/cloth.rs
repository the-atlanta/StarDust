//! Ткань плаща: позиционная динамика (XPBD-подобная), фиксированный шаг,
//! без случайностей - одинаковый вход даёт одинаковый результат.

use crate::collide::Obb;
use crate::math::{self, Xform, V3};

pub const COLS: usize = 11;
pub const ROWS: usize = 17;
const STEP: f32 = 1. / 120.;
const GRAVITY: f32 = -140.;
const THICKNESS: f32 = 0.7;

pub struct Cloth {
    pub nodes: Vec<V3>,
    /// Множитель жёсткости связей (1 = базовая ткань; >1 жёстче, плащ меньше
    /// тянется и меньше болтается по ветру, <1 - мягче/текучее).
    pub stiffness: f32,
    /// Множитель силы ветра (1 = базовая; 0 = без ветра).
    pub wind: f32,
    prev: Vec<V3>,
    time: f32,
}

fn rest(col: usize, row: usize) -> V3 {
    [col as f32 - 5., 24. - row as f32, -2.8]
}

impl Cloth {
    /// Повесить плащ в позе якоря и дать успокоиться.
    pub fn new(anchor: Xform, boxes: &[Obb]) -> Self {
        Self::with_params(anchor, boxes, 1.0, 1.0)
    }

    /// То же с настраиваемой жёсткостью ткани и силой ветра.
    pub fn with_params(anchor: Xform, boxes: &[Obb], stiffness: f32, wind: f32) -> Self {
        let nodes: Vec<V3> = (0..ROWS * COLS).map(|i| anchor.point(rest(i % COLS, i / COLS))).collect();
        let mut cloth = Self { nodes: nodes.clone(), stiffness, wind, prev: nodes, time: 0. };
        for _ in 0..120 {
            cloth.substep(anchor, boxes);
        }
        cloth.time = 0.;
        cloth
    }

    pub fn advance(&mut self, dt: f32, anchor: Xform, boxes: &[Obb]) {
        for _ in 0..(dt / STEP).round().max(1.) as usize {
            self.substep(anchor, boxes);
        }
    }

    fn substep(&mut self, anchor: Xform, boxes: &[Obb]) {
        self.time += STEP;
        let wind = (-6. - 4. * (self.time * 2.1).sin()) * self.wind;
        for i in COLS..ROWS * COLS {
            let velocity = math::scale(math::sub(self.nodes[i], self.prev[i]), 0.985);
            self.prev[i] = self.nodes[i];
            let force = [0., GRAVITY, wind * (i / COLS) as f32 / ROWS as f32];
            self.nodes[i] = math::add(math::add(self.nodes[i], velocity), math::scale(force, STEP * STEP));
        }
        for _ in 0..8 {
            for col in 0..COLS {
                self.nodes[col] = anchor.point(rest(col, 0));
            }
            for row in 0..ROWS {
                for col in 0..COLS {
                    // растяжение, сдвиг, изгиб
                    for (dc, dr, stiffness) in [(1, 0, 1.), (0, 1, 1.), (1, 1, 0.5), (2, 0, 0.2), (0, 2, 0.2)] {
                        if col + dc < COLS && row + dr < ROWS {
                            let length = ((dc * dc + dr * dr) as f32).sqrt();
                            self.link(row * COLS + col, (row + dr) * COLS + col + dc, length, stiffness);
                        }
                    }
                    if col > 0 && row + 1 < ROWS {
                        self.link(row * COLS + col, (row + 1) * COLS + col - 1, 2f32.sqrt(), 0.5);
                    }
                }
            }
            self.collide(boxes);
        }
    }

    fn link(&mut self, a: usize, b: usize, length: f32, stiffness: f32) {
        let delta = math::sub(self.nodes[b], self.nodes[a]);
        let distance = math::len(delta);
        if distance < 1e-6 {
            return;
        }
        let (wa, wb) = (if a < COLS { 0. } else { 1. }, if b < COLS { 0. } else { 1. });
        if wa + wb == 0. {
            return;
        }
        let stiff = (stiffness * self.stiffness).minimum(1.0);
        let fix = math::scale(delta, stiff * (distance - length) / distance / (wa + wb));
        self.nodes[a] = math::add(self.nodes[a], math::scale(fix, wa));
        self.nodes[b] = math::sub(self.nodes[b], math::scale(fix, wb));
    }

    /// Узел внутри бокса выталкивается: торс и ноги - всегда назад (сквозь
    /// тело наперёд плащ не проходит), руки и голова - по ближайшей грани.
    fn collide(&mut self, boxes: &[Obb]) {
        for node in self.nodes.iter_mut().skip(COLS) {
            for b in boxes {
                let local = math::sub(b.frame.inverse_point(*node), b.center);
                let half = b.half.map(|h| h + THICKNESS);
                if (0..3).any(|i| local[i].abs() >= half[i]) {
                    continue;
                }
                let mut out = local;
                let limb = b.name.contains("arm") || b.name.starts_with("hand") || b.name == "head";
                if limb {
                    let axis = (0..3)
                        .min_by(|&i, &j| (half[i] - local[i].abs()).total_cmp(&(half[j] - local[j].abs())))
                        .unwrap_or(2);
                    out[axis] = half[axis].copysign(local[axis]);
                } else {
                    out[2] = -half[2];
                }
                *node = b.frame.point(math::add(out, b.center));
            }
        }
    }
}
