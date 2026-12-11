//! Опциональные пальцы: рука обрезается по y=14, ниже - четыре пальца и
//! большой палец; каждый берёт свой кусок развёртки руки.

use super::parts::{Cut, Kind, Part};
use crate::markup::FingerRects;
use crate::rig::Rig;

pub(super) fn with_fingers(rig: &Rig, parts: Vec<Part>, rects: Option<&FingerRects>) -> Vec<Part> {
    let mut out = Vec::new();
    for part in parts {
        let Kind::Arm(left) = part.kind else {
            out.push(part);
            continue;
        };
        let side = if left { "l" } else { "r" };
        let min = part.min;
        let max = [min[0] + part.size[0], min[1] + part.size[1], min[2] + part.size[2]];
        let rigid = |name: String| Some(rig.bone(&name));
        let whole = Cut { lo: min, hi: max, shift: [0.; 3], bone: None, gap: 0., texture: None };
        // Разметка задаёт только базовый слой; рукав над пальцем тогда не рисуется.
        let own = rects.and_then(|r| if left { r.l } else { r.r });
        let skip = part.outer && own.is_some();
        out.push(Part { cut: Some(Cut { lo: [min[0], 14., min[2]], ..whole }), ..part });
        for i in 0..4 {
            if skip {
                break;
            }
            let z = min[2] + i as f32;
            // Две фаланги; участок разметки делится между ними пополам.
            for (low, bone, half) in [(13., "", 1.), (12., "_tip", 0.)] {
                let cut = Cut {
                    lo: [min[0], low, z],
                    hi: [max[0], low + 1., z + 1.],
                    bone: rigid(format!("finger{}{bone}_{side}", i + 1)),
                    gap: 0.08,
                    texture: own.map(|r| [r[i][0], r[i][1] + (1. - half) * r[i][3] / 2., r[i][2], r[i][3] / 2.]),
                    ..whole
                };
                out.push(Part { cut: Some(cut), ..part });
            }
        }
        if skip {
            continue;
        }
        // Большой палец: колонка со стороны тела, спереди, вынесена на 0.8.
        let (x, shift) = if left { (min[0], -0.8) } else { (max[0] - 1., 0.8) };
        let cut = Cut {
            lo: [x, 13., 1.],
            hi: [x + 1., 15., 2.],
            shift: [shift, 0., 0.],
            bone: rigid(format!("thumb_{side}")),
            gap: 0.05,
            texture: own.map(|r| r[4]),
        };
        out.push(Part { cut: Some(cut), ..part });
    }
    out
}
