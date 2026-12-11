use super::*;

/// `convertBlockbenchAnimation(input, model)` - дословно
/// (animations.ts:179-248): waist-композиция и bake 120 fps.
pub fn convert_blockbench_animation(
    variant: ModelVariant,
    sources: &[Source],
    duration: f32,
    looped: bool,
) -> Vec<ConvertedTrack> {
    let names = [
        BoneIndex::Head,
        BoneIndex::Body,
        BoneIndex::RightArm,
        BoneIndex::LeftArm,
        BoneIndex::RightLeg,
        BoneIndex::LeftLeg,
    ];
    // Waist в TS - отдельная кость "waist" из Blockbench JSON; в наших
    // Source[] её нет (BB_IDLE/BB_SHOW собраны из 6 костей без waist),
    // поэтому waist-каналы пустые (wq = identity), как `parsed.get("waist") ?? empty`.
    // Раньше здесь ошибочно бралась кость Body - из-за этого body-трек
    // вырождался в identity (см. special-case ниже).
    let waist_rotations: Vec<ChannelKey> = Vec::new();
    let waist_positions: Vec<ChannelKey> = Vec::new();
    let waist_pivot = rest(BoneIndex::Body);
    let waist_children = [BoneIndex::Head, BoneIndex::Body, BoneIndex::RightArm, BoneIndex::LeftArm];

    // times: 0, duration, все ключи и сетка 1/120.
    let mut times: Vec<f32> = vec![0., duration];
    for source in sources {
        for &(time, ..) in source.rotations.iter().chain(source.positions.iter()) {
            if time >= 0. && time <= duration {
                times.push(time);
            }
        }
    }
    let mut t = 1. / 120.;
    while t < duration {
        times.push(t);
        t += 1. / 120.;
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    times.dedup();

    let mut tracks: Vec<ConvertedTrack> = Vec::new();
    for &name in &names {
        let data = sources.iter().find(|s| s.bone == name);
        let rotations = data
            .map(|s| if s.bezier { show_rotation_channel(s.rotations) } else { channel(s.rotations) })
            .unwrap_or_default();
        let positions = data
            .map(|s| if s.bezier { show_channel(s.positions) } else { channel(s.positions) })
            .unwrap_or_default();
        let index = name;

        let mut samples = Vec::with_capacity(times.len());
        for &time in &times {
            let wq = blockbench_rotation(sample_channel(&waist_rotations, time, looped));
            let wp = mirror(sample_channel(&waist_positions, time, looped));

            let world = |part: BoneIndex| -> (Quat, Vec3) {
                let (rot_keys, pos_keys) = sources
                    .iter()
                    .find(|s| s.bone == part)
                    .map(|s| {
                        if s.bezier {
                            (show_rotation_channel(s.rotations), show_channel(s.positions))
                        } else {
                            (channel(s.rotations), channel(s.positions))
                        }
                    })
                    .unwrap_or_default();
                let local_q = blockbench_rotation(sample_channel(&rot_keys, time, looped));
                let child = waist_children.contains(&part);
                let q = if child {
                    quat_multiply(wq, local_q)
                } else {
                    local_q
                };
                let position = mirror(sample_channel(&pos_keys, time, looped));
                let shift = sub(pivot(index_of(part)), model_rest(variant, part));
                let mut pos = add(
                    add(model_rest(variant, part), position),
                    sub(shift, rotate(local_q, shift)),
                );
                if child {
                    pos = add(add(waist_pivot, wp), rotate(wq, sub(pos, waist_pivot)));
                }
                (q, pos)
            };

            let (body_q, body_pos) = world(BoneIndex::Body);
            if index == BoneIndex::Body {
                // TS special-case: body-трек = мировая ротация/позиция тела
                // (`if (name === "body") return { rotation: b.q, ... }`),
                // а не generic body⁻¹·current (тот даёт identity).
                let position = sub(body_pos, model_rest(variant, BoneIndex::Body));
                samples.push((time / duration, body_q, position));
                continue;
            }
            let (current_q, current_pos) = world(name);
            let rotation = quat_multiply(quat_invert(body_q), current_q);
            let local = sub(
                rotate(quat_invert(body_q), sub(current_pos, body_pos)),
                sub(model_rest(variant, index), model_rest(variant, BoneIndex::Body)),
            );
            samples.push((time / duration, rotation, local));
        }
        tracks.push(ConvertedTrack {
            bone_index: index,
            samples,
        });
    }
    tracks
}

/// В оригинале `indices` - это BoneIndex кости по имени (`animations.ts`).
pub(crate) fn index_of(bone: BoneIndex) -> BoneIndex {
    bone
}
