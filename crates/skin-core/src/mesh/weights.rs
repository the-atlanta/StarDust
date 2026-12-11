//! Веса вершин по положению в rest-позе.

use super::parts::Kind;
use crate::math::V3;
use crate::rig::Rig;

/// Полуширина зоны сглаживания сустава (пиксели модели).
const SOFT: f32 = 0.7;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Цепочка снизу вверх: (граница по y, кость выше неё).
fn chain(rig: &Rig, y: f32, side: &str, bottom: &str, joints: &[(f32, &str)]) -> ([usize; 2], f32) {
    let name = |base: &str| rig.bone(&format!("{base}{side}"));
    let mut below = name(bottom);
    for &(at, base) in joints {
        let above = name(base);
        if y < at - SOFT {
            return ([below, below], 0.);
        }
        if y <= at + SOFT {
            return ([below, above], smooth((y - at + SOFT) / (2. * SOFT)));
        }
        below = above;
    }
    ([below, below], 0.)
}

pub(super) struct Bind {
    pub kind: Kind,
    pub bone: Option<usize>,
    pub fingers: bool,
}

pub(super) fn weights(rig: &Rig, bind: &Bind, p: V3) -> ([usize; 2], f32) {
    if let Some(bone) = bind.bone {
        return ([bone; 2], 0.);
    }
    let y = p[1];
    let side = |left: bool| if left { "_l" } else { "_r" };
    match bind.kind {
        Kind::Head => {
            // Нижняя передняя часть головы - челюсть.
            let blend = smooth((26.5 - y) / 1.5) * smooth((p[2] - 1.) / 2.);
            ([rig.bone("head"), rig.bone("jaw")], blend)
        }
        Kind::Hat => {
            // Нижние ряды шляпы - волосы своей стороны, свободнее книзу.
            let hair = if p[2].abs() >= p[0].abs() {
                if p[2] > 0. { "hair_front" } else { "hair_back" }
            } else if p[0] > 0. {
                "hair_l"
            } else {
                "hair_r"
            };
            if y < 26.5 {
                let tip = rig.bone(&format!("{hair}_tip"));
                ([rig.bone(hair), tip], smooth((26.5 - y) / 2.))
            } else {
                ([rig.bone("head"), rig.bone(hair)], smooth((29. - y) / 2.5))
            }
        }
        Kind::Torso => chain(rig, y, "", "hips", &[(15., "spine1"), (18., "spine2"), (19.5, "spine3"), (21., "chest"), (22.5, "upper_chest")]),
        Kind::Arm(left) => {
            // С пальцами кисть целиком держится до y=14, где они крепятся.
            let wrist = if bind.fingers { 14.7 } else { 14. };
            chain(rig, y, side(left), "hand", &[
                (wrist, "forearm_twist"),
                (16., "forearm"),
                (17.4, "elbow"),
                (18.6, "upperarm_twist"),
                (20., "upperarm"),
                (22.6, "shoulder"),
            ])
        }
        Kind::Leg(left) => {
            // Носок: передняя часть самого низа стопы.
            if y < 1. && p[2] > 0.5 {
                let (foot, toe) = (format!("foot{}", side(left)), format!("toe{}", side(left)));
                ([rig.bone(&foot), rig.bone(&toe)], smooth(p[2] - 0.5))
            } else {
                chain(rig, y, side(left), "foot", &[(2., "shin_twist"), (4., "shin"), (5.4, "knee"), (6.6, "thigh_twist"), (9., "thigh")])
            }
        }
    }
}
