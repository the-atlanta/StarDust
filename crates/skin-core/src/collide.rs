//! Коллизии: ориентированные боксы сегментов тела и проверка пересечений.

use crate::math::{self, Xform, V3};
use crate::rig::Rig;

#[derive(Clone, Copy)]
pub struct Obb {
    pub name: &'static str,
    pub frame: Xform,
    pub center: V3,
    pub half: V3,
}

/// Боксы по костям (без overlay), в мировых координатах позы.
pub fn body_boxes(rig: &Rig, matrices: &[Xform]) -> Vec<Obb> {
    let arm = if rig.slim { 1.5 } else { 2. };
    let x = 4. + arm;
    let list: [(&str, &str, V3, V3); 14] = [
        ("head", "head", [0., 28., 0.], [4., 4., 4.]),
        ("chest", "chest", [0., 22.5, 0.], [4., 1.5, 2.]),
        ("spine2", "spine2", [0., 19.5, 0.], [4., 1.5, 2.]),
        ("spine1", "spine1", [0., 15., 0.], [4., 3., 2.]),
        ("upperarm_l", "upperarm_l", [x, 21., 0.], [arm, 3., 2.]),
        ("forearm_l", "forearm_l", [x, 16., 0.], [arm, 2., 2.]),
        ("hand_l", "hand_l", [x, 13., 0.], [arm, 1., 2.]),
        ("upperarm_r", "upperarm_r", [-x, 21., 0.], [arm, 3., 2.]),
        ("forearm_r", "forearm_r", [-x, 16., 0.], [arm, 2., 2.]),
        ("hand_r", "hand_r", [-x, 13., 0.], [arm, 1., 2.]),
        ("thigh_l", "thigh_l", [2., 9., 0.], [2., 3., 2.]),
        ("shin_l", "shin_l", [2., 3., 0.], [2., 3., 2.]),
        ("thigh_r", "thigh_r", [-2., 9., 0.], [2., 3., 2.]),
        ("shin_r", "shin_r", [-2., 3., 0.], [2., 3., 2.]),
    ];
    list.iter()
        .map(|&(name, bone, center, half)| Obb { name, frame: matrices[rig.bone(bone)], center, half })
        .collect()
}

impl Obb {
    fn world_center(&self) -> V3 {
        self.frame.point(self.center)
    }
    fn axes(&self) -> [V3; 3] {
        [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(|a| math::rotate(self.frame.rot, a))
    }

    /// Глубина проникновения (SAT), 0 - не пересекаются.
    pub fn depth(&self, other: &Obb) -> f32 {
        let (a, b) = (self.axes(), other.axes());
        let delta = math::sub(other.world_center(), self.world_center());
        let mut axes: Vec<V3> = a.iter().chain(&b).copied().collect();
        for x in a {
            for y in b {
                axes.push(math::cross(x, y));
            }
        }
        let radius = |own: &[V3; 3], half: V3, n: V3| (0..3).map(|i| math::dot(own[i], n).abs() * half[i]).sum::<f32>();
        let mut depth = f32::MAX;
        for axis in axes {
            if math::len(axis) < 1e-3 {
                continue;
            }
            let n = math::norm(axis);
            let overlap = radius(&a, self.half, n) + radius(&b, other.half, n) - math::dot(delta, n).abs();
            if overlap <= 0. {
                return 0.;
            }
            depth = depth.minimum(overlap);
        }
        depth
    }
}

/// Пересечения несоседних сегментов глубже порога.
pub fn penetrations(boxes: &[Obb], threshold: f32) -> Vec<(&'static str, &'static str, f32)> {
    let group = |n: &str| match n {
        "head" => 0,
        "chest" | "spine1" | "spine2" => 1,
        n if n.ends_with("arm_l") || n == "hand_l" => 2,
        n if n.ends_with("arm_r") || n == "hand_r" => 3,
        n if n.ends_with("_l") => 4,
        _ => 5,
    };
    let mut out = Vec::new();
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            let (ga, gb) = (group(a.name), group(b.name));
            // Одна цепь и естественные стыки (плечо-торс, шея, таз) не считаются.
            let joint = a.name.starts_with("upperarm") || b.name.starts_with("upperarm");
            let touching = |x: u8, y: u8| (ga, gb) == (x, y) || (ga, gb) == (y, x);
            if ga == gb || touching(0, 1) || touching(1, 4) || touching(1, 5) || (joint && (ga == 1 || gb == 1)) {
                continue;
            }
            let depth = a.depth(b);
            if depth > threshold {
                out.push((a.name, b.name, depth));
            }
        }
    }
    out
}
