use super::*;

/// Золотые матрицы сняты с оригинального JS либы в node:
/// `createPlayerSkeleton("slim")` + `computeBoneMatrices` (rest-поза).
/// Значения - трансляции (матрица column-major).
#[test]
fn node_golden_rest_matrices() {
    let skeleton = create_player_skeleton(ModelVariant::Slim);
    let mut matrices = [mat4_identity(); 16];
    compute_bone_matrices(&skeleton, &mut matrices);

    let golden: [(BoneIndex, [f32; 3]); 12] = [
        (BoneIndex::Root, [0., 0., 0.]),
        (BoneIndex::Head, [0., 24., 0.]),
        (BoneIndex::Body, [0., 24., 0.]),
        (BoneIndex::LeftArm, [5.5, 24., 0.]),
        (BoneIndex::RightArm, [-5.5, 24., 0.]),
        (BoneIndex::LeftLeg, [2., 12., 0.]),
        (BoneIndex::RightLeg, [-2., 12., 0.]),
        (BoneIndex::HeadOverlay, [0., 24., 0.]),
        (BoneIndex::BodyOverlay, [0., 24., 0.]),
        (BoneIndex::LeftArmOverlay, [5.5, 24., 0.]),
        (BoneIndex::RightArmOverlay, [-5.5, 24., 0.]),
        (BoneIndex::Cape, [0., 24., -2.]),
    ];
    for (bone, translation) in golden {
        let m = matrices[bone as usize];
        for axis in 0..3 {
            let got = m[12 + axis];
            assert!(
                (got - translation[axis]).abs() < 1e-4,
                "{bone:?} axis {axis}: {got} vs {}",
                translation[axis]
            );
        }
    }
    // Крылья имеют начальный поворот из PlayerModel.ts (restore elytra rotation).
    let wing = matrices[BoneIndex::LeftWing as usize];
    assert!((wing[0] - 0.9659).abs() < 1e-3, "wing[0] = {}", wing[0]);
    assert!((wing[1] - 0.2522).abs() < 1e-3, "wing[1] = {}", wing[1]);
}

/// Золотые матрицы повёрнутой позы сняты в node с оригинального JS:
/// Head = Euler(-20°, 30°, 0), RightArm = (-23°, 0, -2.5°),
/// LeftArm = (10°, 0, 2.5°), Body = (5°, -27.5°, 0), slim.
#[test]
fn node_golden_rotated_matrices() {
    let mut skeleton = create_player_skeleton(ModelVariant::Slim);
    set_bone_rotation(&mut skeleton, BoneIndex::Head, quat_from_euler(deg_to_rad(-20.), deg_to_rad(30.), 0.));
    set_bone_rotation(&mut skeleton, BoneIndex::RightArm, quat_from_euler(deg_to_rad(-23.), 0., deg_to_rad(-2.5)));
    set_bone_rotation(&mut skeleton, BoneIndex::LeftArm, quat_from_euler(deg_to_rad(10.), 0., deg_to_rad(2.5)));
    set_bone_rotation(&mut skeleton, BoneIndex::Body, quat_from_euler(deg_to_rad(5.), deg_to_rad(-27.5), 0.));
    let mut matrices = [mat4_identity(); 16];
    compute_bone_matrices(&skeleton, &mut matrices);

    let golden_head: [f32; 16] = [0.98512, -0.16889, -0.03171, 0., 0.15793, 0.96256, -0.22032, 0., 0.06774, 0.21204, 0.97491, 0., 0., 24., 0., 1.];
    let golden_right_arm: [f32; 16] = [0.8783, -0.08152, 0.47111, 0., 0.21894, 0.94455, -0.24472, 0., -0.42504, 0.31808, 0.84745, 0., -4.87856, 24.22134, -2.52995, 1.];

    for (index, got) in matrices[BoneIndex::Head as usize].iter().enumerate() {
        assert!((got - golden_head[index]).abs() < 1e-4, "Head[{index}]: {got} vs {}", golden_head[index]);
    }
    for (index, got) in matrices[BoneIndex::RightArm as usize].iter().enumerate() {
        assert!((got - golden_right_arm[index]).abs() < 1e-4, "RightArm[{index}]: {got} vs {}", golden_right_arm[index]);
    }
}

/// `rotation()` из animations.ts: ноль -> identity, и ZYX-конверсия
/// с инверсией X/Z совпадает с формулой источника.
#[test]
fn blockbench_rotation_matches_source_formula() {
    let identity = blockbench_rotation([0., 0., 0.]);
    assert!((identity[3] - 1.).abs() < 1e-6);
    // Поворот только по Y: чистый кватернион вокруг Y.
    let y_only = blockbench_rotation([0., 90., 0.]);
    let half = (90f32.to_radians() / 2.).sin();
    assert!((y_only[1] - half).abs() < 1e-5, "y = {}", y_only[1]);
    assert!(y_only[0].abs() < 1e-6 && y_only[2].abs() < 1e-6);
    // X инвертируется: Blockbench +30° по X = -30° в базисе рендерера.
    let x_pos = blockbench_rotation([30., 0., 0.]);
    let x_neg = blockbench_rotation([-30., 0., 0.]);
    assert!((x_pos[0] + x_neg[0]).abs() < 1e-6);
}

/// `sampleCurve` - catmull-rom: на равных точках середина равна им.
#[test]
fn sample_curve_interpolates() {
    let points = [(0., 0., 0., 0.), (1., 10., 20., 30.), (2., 20., 40., 60.)];
    let mid = sample_curve(&points, 1.);
    assert_eq!(mid, [10., 20., 30.]);
    let between = sample_curve(&points, 0.5);
    assert!(between[0] > 0. && between[0] < 10.);
}

/// `mat4MultiplyMut(out, a, b)` в терминах кода = b·a: проверяем на
/// translate(0,24,0) · translate(5.5,0,0) - результат как в node.
#[test]
fn multiply_keeps_original_order_semantics() {
    let a = mat4_translate(mat4_identity(), [0., 24., 0.]);
    let b = mat4_translate(mat4_identity(), [5.5, 0., 0.]);
    let ab = mat4_multiply(a, b);
    assert_eq!(&ab[12..15], &[5.5, 24., 0.]);
}

/// UV-карта головы classic: front 8..16 по U, side 8..16 по V.
#[test]
fn classic_head_uv_matches_source() {
    let uv = get_classic_skin_uv();
    assert_eq!(uv.head.inner.front, FaceUV { u1: 8., v1: 8., u2: 16., v2: 16. });
    assert_eq!(uv.head.inner.right, FaceUV { u1: 0., v1: 8., u2: 8., v2: 16. });
    assert_eq!(uv.head.outer.front, FaceUV { u1: 40., v1: 8., u2: 48., v2: 16. });
    // slim: правая рука 3 шириной
    let slim = get_slim_skin_uv();
    assert_eq!(slim.right_arm.inner.front, FaceUV { u1: 44., v1: 20., u2: 47., v2: 32. });
    // Cape UV (layout "cape"): front/back обменены относительно standard.
    let cape = get_cape_uv();
    let standard = create_box_uv(0., 0., 10., 16., 1.);
    assert_eq!(cape.front, standard.back);
    assert_eq!(cape.back, standard.front);
    assert_eq!(cape.back, FaceUV { u1: 1., v1: 1., u2: 11., v2: 17. });
    assert_eq!(cape.right, standard.right);
}

/// Шейдинг из шейдера: свет +Z → фронт 1.0, бок 0.6, верх 0.6.
#[test]
fn shader_lighting_values() {
    let light = light_direction([0., 16., 50.], [0., 16., 0.]);
    assert_eq!(light, [0., 0., 1.]);
    assert!((shade([0., 0., 1.], light) - 1.0).abs() < 1e-5);
    assert!((shade([1., 0., 0.], light) - 0.6).abs() < 1e-5);
    assert!((shade([0., 1., 0.], light) - 0.6).abs() < 1e-5);
}
