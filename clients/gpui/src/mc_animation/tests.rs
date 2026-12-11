use super::*;
use crate::mc_model::{create_player_skeleton, ModelVariant};

fn test_animation(looped: bool) -> Animation {
    let mut start = Keyframe::new(0.);
    start.rotation = Some(quat_identity());
    let mut end = Keyframe::new(1.);
    end.rotation = Some([0., std::f32::consts::FRAC_1_SQRT_2, 0., std::f32::consts::FRAC_1_SQRT_2]); // 90° вокруг Y
    Animation {
        name: "test".into(),
        duration: 1.0,
        looped,
        tracks: vec![AnimationTrack {
            bone_index: BoneIndex::Head,
            keyframes: vec![start, end],
        }],
    }
}

#[test]
fn binary_search_matches_source_edge_cases() {
    let keys = vec![Keyframe::new(0.2), Keyframe::new(0.5), Keyframe::new(0.9)];
    assert_eq!(binary_search_keyframe(&keys, 0.0), 0);
    assert_eq!(binary_search_keyframe(&keys, 0.2), 0);
    assert_eq!(binary_search_keyframe(&keys, 0.6), 1);
    assert_eq!(binary_search_keyframe(&keys, 0.95), 2);
}

#[test]
fn controller_interpolates_and_loops() {
    let skeleton = create_player_skeleton(ModelVariant::Slim);
    let mut controller = AnimationController::new(skeleton);
    controller.play(test_animation(true), AnimationConfig::default());
    assert!(controller.is_playing());

    controller.update(0.5);
    let head = controller.skeleton.bone(BoneIndex::Head).unwrap();
    // На середине - 45° вокруг Y: q = (0, sin22.5, 0, cos22.5).
    let half = (45f32.to_radians() / 2.).sin();
    assert!((head.rotation[1] - half).abs() < 1e-3, "y = {}", head.rotation[1]);
    assert!((controller.progress() - 0.5).abs() < 1e-3);

    // Зацикленная анимация продолжает идти после конца.
    controller.update(0.75);
    assert!(controller.is_playing());
    assert!((controller.progress() - 0.25).abs() < 1e-3);
}

#[test]
fn oneshot_finishes_and_clamps() {
    let skeleton = create_player_skeleton(ModelVariant::Classic);
    let mut controller = AnimationController::new(skeleton);
    controller.play(test_animation(false), AnimationConfig::default());
    controller.update(2.0);
    assert!(controller.is_finished());
    let head = controller.skeleton.bone(BoneIndex::Head).unwrap();
    assert!((head.rotation[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
}

#[test]
fn amplitude_scales_towards_identity() {
    let skeleton = create_player_skeleton(ModelVariant::Slim);
    let mut controller = AnimationController::new(skeleton);
    controller.play(
        test_animation(false),
        AnimationConfig {
            speed: None,
            amplitude: Some(0.5),
        },
    );
    controller.update(1.0);
    let head = controller.skeleton.bone(BoneIndex::Head).unwrap();
    // 45° вокруг Y при amplitude 0.5.
    let half = (45f32.to_radians() / 2.).sin();
    assert!((head.rotation[1] - half).abs() < 1e-3);
}

#[test]
fn channel_sampling_matches_source_semantics() {
    // step держит значение до следующего ключа
    let step = [
        ChannelKey::new(0., [0., 0., 0.], [1., 2., 3.], Interpolation::Step),
        ChannelKey::new(1., [1., 2., 3.], [4., 5., 6.], Interpolation::Linear),
    ];
    assert_eq!(sample_channel(&step, 0.5, false), [1., 2., 3.]);
    // linear в середине
    let linear_keys = [
        ChannelKey::new(0., [0., 0., 0.], [0., 0., 0.], Interpolation::Linear),
        // before == after у непрерывного ключа; в сегменте берётся b.before.
        ChannelKey::new(1., [10., 10., 10.], [10., 10., 10.], Interpolation::Linear),
    ];
    let mid = sample_channel(&linear_keys, 0.5, false);
    assert!((mid[0] - 5.).abs() < 1e-5, "mid = {mid:?}");
    // catmull-rom на равных точках даёт середину отрезка
    let spline = [
        ChannelKey::new(0., [0., 0., 0.], [0., 0., 0.], Interpolation::CatmullRom),
        ChannelKey::new(1., [0., 0., 0.], [10., 0., 0.], Interpolation::CatmullRom),
        ChannelKey::new(2., [10., 0., 0.], [20., 0., 0.], Interpolation::CatmullRom),
    ];
    let value = sample_channel(&spline, 1.5, false);
    assert!(value[0] > 10. && value[0] < 20., "spline = {value:?}");
}

#[test]
fn easing_curves_match_source() {
    assert_eq!(linear(0.3), 0.3);
    assert!((ease_in_out_sine(0.5) - 0.5).abs() < 1e-6);
    assert!((bounce(0.)).abs() < 1e-6);
    assert!((elastic(0.)).abs() < 1e-6 && (elastic(1.) - 1.).abs() < 1e-6);
    assert!((ease_out_cubic(1.) - 1.).abs() < 1e-6);
}
