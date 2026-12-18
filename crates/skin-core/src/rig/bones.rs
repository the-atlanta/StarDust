//! Список костей и суставов. Порядок - родитель раньше ребёнка.

use std::from::From;

use super::{Bone, Rig};
use crate::math::V3;

const SIDES: [(&str, f32); 2] = [("l", 1.), ("r", -1.)];

#[derive(From)]
struct Builder(Vec<Bone>);

impl Builder {
    fn find(&self, name: &str) -> usize {
        self.0.iter().position(|b| b.name == name).unwrap_or(0)
    }

    fn put(&mut self, name: String, parent: &str, joint: V3) {
        let parent = self.find(parent);
        // Имён конечное число (по ригу на модель), поэтому leak безопасен.
        let name: &'static str = Box::leak(name.into_boxed_str());
        self.0.push(Bone { name, parent, joint, half_of: None });
    }

    fn link(&mut self, name: &str, source: &str) {
        let (at, source) = (self.find(name), self.find(source));
        self.0[at].half_of = Some(source);
    }
}

impl Rig {
    pub fn player(slim: bool) -> Self {
        let mut b = Builder::from(Vec::new());
        let one = |b: &mut Builder, name: &str, parent: &str, joint: V3| b.put(name.to_string(), parent, joint);
        one(&mut b, "root", "", [0.; 3]);
        // Торс и голова.
        for (name, parent, y) in [
            ("hips", "root", 12.),
            ("spine1", "hips", 15.),
            ("spine2", "spine1", 18.),
            ("spine3", "spine2", 19.5),
            ("chest", "spine3", 21.),
            ("upper_chest", "chest", 22.5),
            ("neck", "upper_chest", 24.),
            ("neck2", "neck", 24.5),
            ("head", "neck2", 25.),
        ] {
            one(&mut b, name, parent, [0., y, 0.]);
        }
        one(&mut b, "jaw", "head", [0., 26.5, 1.]);
        for (name, at) in [("front", [0., 29., 4.]), ("back", [0., 29., -4.]), ("l", [4., 29., 0.]), ("r", [-4., 29., 0.])] {
            b.put(format!("hair_{name}"), "head", at);
            b.put(format!("hair_{name}_tip"), &format!("hair_{name}"), [at[0], 26.5, at[2]]);
        }
        one(&mut b, "cape", "upper_chest", [0., 24., -2.5]);
        let arm = if slim { 3. } else { 4. };
        let x = 4. + arm / 2.;
        for (side, s) in SIDES {
            let n = |base: &str| format!("{base}_{side}");
            b.put(n("clavicle"), "upper_chest", [s * 2., 22., 0.]);
            b.put(n("shoulder"), &n("clavicle"), [s * x, 22., 0.]);
            b.put(n("upperarm"), &n("clavicle"), [s * x, 22., 0.]);
            b.put(n("upperarm_twist"), &n("upperarm"), [s * x, 20., 0.]);
            b.put(n("elbow"), &n("upperarm_twist"), [s * x, 18., 0.]);
            b.put(n("forearm"), &n("upperarm_twist"), [s * x, 18., 0.]);
            b.put(n("forearm_twist"), &n("forearm"), [s * x, 16., 0.]);
            b.put(n("hand"), &n("forearm_twist"), [s * x, 14., 0.]);
            for i in 0..4 {
                let z = i as f32 - 1.5;
                let finger = format!("finger{}_{side}", i + 1);
                b.put(finger.clone(), &n("hand"), [s * x, 14., z]);
                b.put(format!("finger{}_tip_{side}", i + 1), &finger, [s * x, 13., z]);
            }
            b.put(n("thumb"), &n("hand"), [s * (x - arm / 2.), 15., 1.5]);
            b.put(n("thumb_tip"), &n("thumb"), [s * (x - arm / 2. - 0.8), 14., 1.5]);
            b.link(&n("shoulder"), &n("upperarm"));
            b.link(&n("elbow"), &n("forearm"));
        }
        // Лицо.
        for (side, s) in SIDES {
            for (name, y) in [("eyelid", 26.), ("brow", 27.5), ("cheek", 25.), ("blush", 25.), ("blush_puff", 25.)] {
                b.put(format!("{name}_{side}"), "head", [s * 2., y, 4.]);
            }
        }
        for name in ["mouth", "mouth_open", "pout"] {
            one(&mut b, name, "jaw", [0., 24.5, 4.]);
        }
        for (side, s) in SIDES {
            let n = |base: &str| format!("{base}_{side}");
            b.put(n("thigh"), "hips", [s * 2., 12., 0.]);
            b.put(n("thigh_twist"), &n("thigh"), [s * 2., 9., 0.]);
            b.put(n("knee"), &n("thigh_twist"), [s * 2., 6., 0.]);
            b.put(n("shin"), &n("thigh_twist"), [s * 2., 6., 0.]);
            b.put(n("shin_twist"), &n("shin"), [s * 2., 4., 0.]);
            b.put(n("foot"), &n("shin_twist"), [s * 2., 2., 0.]);
            b.put(n("toe"), &n("foot"), [s * 2., 1., 0.5]);
            b.link(&n("knee"), &n("shin"));
        }
        Self { bones: b.0, slim }
    }
}
