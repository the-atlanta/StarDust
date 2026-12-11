use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Interpolation {
    Linear,
    Step,
    Bezier,
    CatmullRom,
}

/// Один ключ канала Blockbench: значения до/после и кривые.
#[derive(Clone, Copy, Debug)]
pub struct ChannelKey {
    pub time: f32,
    pub before: Vec3,
    pub after: Vec3,
    pub interpolation: Interpolation,
    pub bezier_right: Option<Vec3>,
    pub bezier_left: Option<Vec3>,
    pub bezier_right_time: Option<Vec3>,
    pub bezier_left_time: Option<Vec3>,
}

impl ChannelKey {
    pub fn new(time: f32, before: Vec3, after: Vec3, interpolation: Interpolation) -> Self {
        Self {
            time,
            before,
            after,
            interpolation,
            bezier_right: None,
            bezier_left: None,
            bezier_right_time: None,
            bezier_left_time: None,
        }
    }
}

/// `sample(keys, time, loop)` - дословно: step, bezier с итеративным
/// решением времени по каждой оси, catmull-rom с граничными соседями.
pub fn sample_channel(keys: &[ChannelKey], time: f32, looped: bool) -> Vec3 {
    if keys.is_empty() {
        return [0., 0., 0.];
    }
    if time < keys[0].time {
        return keys[0].before;
    }
    let Some(i) = keys.iter().position(|k| k.time > time) else {
        return keys[keys.len() - 1].after;
    };
    let a = &keys[i - 1];
    let b = &keys[i];
    let t = (time - a.time) / (b.time - a.time);

    if a.interpolation == Interpolation::Step {
        return a.after;
    }

    if a.interpolation == Interpolation::Bezier || b.interpolation == Interpolation::Bezier {
        let c1 = a.bezier_right.unwrap_or(a.after);
        let c2 = b.bezier_left.unwrap_or(b.before);
        let mut out = [0f32; 3];
        for axis in 0..3 {
            let time1 = a
                .bezier_right_time
                .map(|v| (v[axis] - a.time) / (b.time - a.time))
                .unwrap_or(1. / 3.);
            let time2 = b
                .bezier_left_time
                .map(|v| (v[axis] - a.time) / (b.time - a.time))
                .unwrap_or(2. / 3.);
            let mut u = t;
            for _ in 0..8 {
                let one = 1. - u;
                let curve_time =
                    3. * one * one * u * time1 + 3. * one * u * u * time2 + u * u * u;
                let derivative =
                    3. * one * one * time1 + 6. * one * u * (time2 - time1) + 3. * u * u * (1. - time2);
                if derivative.abs() < 1e-8 {
                    break;
                }
                u = (u - (curve_time - t) / derivative).clamp(0., 1.);
            }
            let one = 1. - u;
            out[axis] = one * one * one * a.after[axis]
                + 3. * one * one * u * c1[axis]
                + 3. * one * u * u * c2[axis]
                + u * u * u * b.before[axis];
        }
        return out;
    }

    if a.interpolation == Interpolation::CatmullRom || b.interpolation == Interpolation::CatmullRom {
        let previous = if looped && i == 1 {
            keys[keys.len() - 2]
        } else {
            keys[i.saturating_sub(2)]
        };
        let following = if looped && i == keys.len() - 1 {
            keys[1]
        } else {
            keys[(i + 1).min(keys.len() - 1)]
        };
        let prev = previous.after;
        let next = following.before;
        let mut out = [0f32; 3];
        for k in 0..3 {
            out[k] = 0.5
                * (2. * a.after[k]
                    + (-prev[k] + b.before[k]) * t
                    + (2. * prev[k] - 5. * a.after[k] + 4. * b.before[k] - next[k]) * t * t
                    + (-prev[k] + 3. * a.after[k] - 3. * b.before[k] + next[k]) * t * t * t);
        }
        return out;
    }

    [
        a.after[0] + (b.before[0] - a.after[0]) * t,
        a.after[1] + (b.before[1] - a.after[1]) * t,
        a.after[2] + (b.before[2] - a.after[2]) * t,
    ]
}
