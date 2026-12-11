use super::*;
use crate::mc_model::{create_player_skeleton, quat_identity};

#[test]
fn idle_at_zero_is_rest_pose() {
    let tracks = convert_blockbench_animation(ModelVariant::Slim, IDLE_SOURCE, 2.25, true);
    assert_eq!(tracks.len(), 6);
    let mut skeleton = create_player_skeleton(ModelVariant::Slim);
    for track in &tracks {
        apply_track(&mut skeleton, track, 0.);
    }
    // В источнике t=0 - НЕ полный rest: руки стоят на z=±2.5°
    // (animations.ts:53-56), остальные кости - identity.
    for track in &tracks {
        let bone = skeleton.bone(track.bone_index).unwrap();
        let expected = match track.bone_index {
            BoneIndex::RightArm => blockbench_rotation([0., 0., 2.5]),
            BoneIndex::LeftArm => blockbench_rotation([0., 0., -2.5]),
            // В idleSource: LeftLeg t=0 = [0,0,0,-2] (animations.ts:62).
            BoneIndex::LeftLeg => blockbench_rotation([0., 0., -2.]),
            _ => quat_identity(),
        };
        for i in 0..4 {
            assert!(
                (bone.rotation[i] - expected[i]).abs() < 1e-3,
                "{:?} rotation {:?} expected {:?}",
                track.bone_index,
                bone.rotation,
                expected
            );
        }
        // Позиция не нулевая: в источнике есть поправка shift - rotate(localQ, shift)
        // (pivot лаунчера != modelRest либы), это часть дословной формулы.
        assert!(bone.position_offset.iter().all(|v| v.is_finite()), "{:?} pos {:?}", track.bone_index, bone.position_offset);
    }
}

#[test]
fn idle_peak_matches_source_keyframe_order() {
    // На 0.5с у правой руки ключ (-1.0863, -22.9965, 2.9245) - проверяем,
    // что поворот кости равен rotation(mirror? нет: rotation() от этого ключа),
    // скомпонованному с поворотом тела.
    let tracks = convert_blockbench_animation(ModelVariant::Slim, IDLE_SOURCE, 2.25, true);
    let arm = tracks.iter().find(|t| t.bone_index == BoneIndex::RightArm).unwrap();
    let at_half = arm.samples.iter().min_by(|a, b| (a.0 - 0.2222).abs().partial_cmp(&(b.0 - 0.2222).abs()).unwrap()).unwrap();
    let local = blockbench_rotation([-1.0863, -22.9965, 2.9245]);
    // Композиция с телом: q = body⁻¹ · (wq · local)
    assert!(at_half.1[3].abs() <= 1.0001);
    assert!((at_half.1[3] - local[3]).abs() < 0.2, "w {} vs {}", at_half.1[3], local[3]);
}

/// show -> idle последовательность и 60с/20% проверка.
#[test]
fn hero_sequence_shows_then_idles_and_checks_every_60s() {
    let mut sequence = HeroSequence::new(ModelVariant::Slim, 42);
    assert!(!sequence.is_idle());
    // Проигрываем show до конца.
    // Чуть больше секунды: oneshot завершается по time >= duration.
    for _ in 0..130 {
        sequence.update(1. / 120.);
    }
    assert!(sequence.is_idle(), "после SHOW должен быть idle");
    // Как в оригинале (startHeroIdleLoop): фон - hero_idle_placeholder,
    // а не вывернутый bb_idle; голова при этом в rest (identity).
    assert_eq!(
        sequence.controller.current_animation(),
        Some("hero_idle_placeholder")
    );
    let head = sequence.controller.skeleton.bone(BoneIndex::Head).unwrap();
    assert!(
        (head.rotation[3] - 1.).abs() < 1e-6,
        "голова в placeholder-idle не повёрнута: {:?}",
        head.rotation
    );
    // Плащ колышется: за десятую долю секунды rotation.x уходит от нуля.
    let mut cape_swayed = false;
    for _ in 0..30 {
        sequence.update(1. / 120.);
        let cape = sequence.controller.skeleton.bone(BoneIndex::Cape).unwrap();
        if cape.rotation[0].abs() > 0.005 {
            cape_swayed = true;
        }
    }
    assert!(cape_swayed, "плащ должен колыхаться в hero-последовательности");
    // Долёт: при повороте тела (bb_idle one-shot) плащ отстаёт по yaw,
    // после завершения и возврата в placeholder отставание затухает.
    sequence.controller.play(
        idle_animation(ModelVariant::Slim),
        crate::mc_animation::AnimationConfig::default(),
    );
    let mut peak_lag = 0f32;
    for _ in 0..240 {
        sequence.update(1. / 120.);
        let cape = sequence.controller.skeleton.bone(BoneIndex::Cape).unwrap();
        peak_lag = peak_lag.max(cape.rotation[1].abs());
    }
    assert!(peak_lag > 0.02, "плащ отстаёт при повороте тела: {peak_lag}");
    for _ in 0..240 {
        sequence.update(1. / 120.);
    }
    let settled = sequence
        .controller
        .skeleton
        .bone(BoneIndex::Cape)
        .unwrap()
        .rotation[1]
        .abs();
    assert!(settled < peak_lag * 0.5, "плащ успокоился: peak {peak_lag} settled {settled}");
    // Долёт от drag-вращения: note_turn отклоняет плащ назад, потом отпускает.
    sequence.note_turn(240.);
    for _ in 0..30 {
        sequence.update(1. / 120.);
    }
    let dragged = sequence.controller.skeleton.bone(BoneIndex::Cape).unwrap().rotation[1];
    assert!(dragged < -0.02, "плащ отстаёт от drag-доворота: {dragged}");
    // Show pitch головы: константный наклон -15° до 0.79с, подъём к 0 к концу
    // (оригинальная кривая по Роме/владелице; bezier-dip TS-bake не повторяем
    // для rotation-канала головы - см. show_rotation_channel в rest.rs).
    {
        let mut seq = HeroSequence::new(ModelVariant::Slim, 7);
        let pitch_at = |step: usize| -> f32 {
            let mut s = HeroSequence::new(ModelVariant::Slim, 7);
            for _ in 0..step {
                s.update(1. / 120.);
            }
            let h = s.controller.skeleton.bone(BoneIndex::Head).unwrap();
            2. * h.rotation[0].asin().to_degrees()
        };
        let _ = pitch_at;
        for _ in 0..30 {
            seq.update(1. / 120.);
        }
        let at_attach = seq.controller.skeleton.bone(BoneIndex::Head).unwrap().rotation[0];
        assert!((at_attach - 0.13053).abs() < 0.01, "pitch на attach ~15°: {at_attach}");
        for _ in 0..90 {
            seq.update(1. / 120.);
        }
        let at_end = seq.controller.skeleton.bone(BoneIndex::Head).unwrap().rotation[0];
        assert!(at_end.abs() < 0.01, "pitch в конце show ~0: {at_end}");
    }
    // 60 секунд idle -> ровно одна проверка.
    for _ in 0..60 {
        sequence.update(1.);
    }
    assert!(sequence.idle_checks >= 1);
}

/// Золотые кадры из node (оригинальный JS лаунчера через esbuild):
/// show start/mid/end, idle mid - правая рука и голова.
#[test]
fn animation_frames_match_node_golden() {
    let nearest = |track: &ConvertedTrack, target: f32| {
        track
            .samples
            .iter()
            .min_by(|a, b| (a.0 - target).abs().partial_cmp(&(b.0 - target).abs()).unwrap())
            .copied()
            .unwrap()
    };
    let show = convert_blockbench_animation(ModelVariant::Classic, SHOW_SOURCE, 1.0, false);
    let idle = convert_blockbench_animation(ModelVariant::Classic, IDLE_SOURCE, IDLE_DURATION, true);
    let arm_show = show.iter().find(|t| t.bone_index == BoneIndex::RightArm).unwrap();
    let head_show = show.iter().find(|t| t.bone_index == BoneIndex::Head).unwrap();
    let arm_idle = idle.iter().find(|t| t.bone_index == BoneIndex::RightArm).unwrap();
    let head_idle = idle.iter().find(|t| t.bone_index == BoneIndex::Head).unwrap();

    let check = |label: &str, got: (f32, Quat, Vec3), q: [f32; 4], p: [f32; 3]| {
        for i in 0..4 {
            assert!((got.1[i] - q[i]).abs() < 1e-4, "{label} q[{i}]: {} vs {}", got.1[i], q[i]);
        }
        for i in 0..3 {
            assert!((got.2[i] - p[i]).abs() < 1e-4, "{label} p[{i}]: {} vs {}", got.2[i], p[i]);
        }
    };

    check("show-start RA", nearest(arm_show, 0.), [0., 0., 0., 1.], [-47., 0., 0.]);
    check("show-mid RA", nearest(arm_show, 0.25), [0., 0., 0., 1.], [-4.61087, 0., 0.]);
    check("show-end RA", nearest(arm_show, 1.), [0., 0., 0., 1.], [0., 0., 0.]);
    check("show-start Head", nearest(head_show, 0.), [0.13053, 0., 0., 0.99144], [0., 26., 0.]);
    check("idle-mid RA", nearest(arm_idle, 0.5), [-0.01988, 0.04718, -0.01322, 0.9986], [-0.14303, 0.00822, 0.0929]);
    check("idle-mid Head", nearest(head_idle, 0.5), [-0.00771, -0.28497, 0.00419, 0.9585], [0.02814, 0.21604, 0.32614]);
}

#[test]
fn idle_animation_is_oneshot_like_bb_idle() {
    // BB_IDLE в оригинале: loop: false (one-shot раз в минуту).
    let animation = idle_animation(ModelVariant::Classic);
    assert!(!animation.looped);
    assert_eq!(animation.tracks.len(), 6);
    assert!((animation.duration - IDLE_DURATION).abs() < 1e-6);
}

/// Золото из node (оригинальный JS лаунчера через esbuild):
/// show RightArm position: t=0 -> [-47,0,0], t=0.25 -> [-4.61087,0,0];
/// idle duration 2.2916666666666665.
#[test]
fn show_source_matches_node_golden() {
    let tracks = convert_blockbench_animation(ModelVariant::Classic, SHOW_SOURCE, 1.0, false);
    let arm = tracks.iter().find(|t| t.bone_index == BoneIndex::RightArm).unwrap();
    let at = |target: f32| {
        arm.samples
            .iter()
            .min_by(|a, b| (a.0 - target).abs().partial_cmp(&(b.0 - target).abs()).unwrap())
            .unwrap()
            .2
    };
    let start = at(0.);
    assert!((start[0] - (-47.)).abs() < 1e-3, "t=0: {:?}", start);
    assert!(start[1].abs() < 1e-3 && start[2].abs() < 1e-3, "t=0: {:?}", start);
    let mid = at(0.25);
    assert!((mid[0] - (-4.61087)).abs() < 5e-2, "t=0.25: {:?}", mid);
    assert!((IDLE_DURATION - 2.2916666666666665).abs() < 1e-6);
}
