use crate::anim::Clip;
use crate::cloth::Cloth;
use crate::collide;
use crate::math::{self, Xform};
use crate::rig::Rig;

#[test]
fn rest_pose_is_identity() {
    let rig = Rig::player(false);
    for m in rig.skin_matrices(&rig.rest_pose(), Xform::IDENTITY) {
        assert!(math::len(math::sub(m.point([1., 2., 3.]), [1., 2., 3.])) < 1e-4);
    }
    assert!(rig.bones.len() >= 30);
}

#[test]
fn elbow_moves_only_the_forearm_chain() {
    let rig = Rig::player(false);
    let mut pose = rig.rest_pose();
    pose.rot[rig.bone("forearm_l")] = [-90., 0., 0.];
    let m = rig.skin_matrices(&pose, Xform::IDENTITY);
    let hand = m[rig.bone("hand_l")].point([6., 14., 0.]);
    assert!(math::len(math::sub(hand, [6., 18., 4.])) < 1e-3, "{hand:?}");
    assert!(math::len(math::sub(m[rig.bone("upperarm_l")].point([6., 20., 0.]), [6., 20., 0.])) < 1e-3);
}

#[test]
fn clip_rejects_unknown_bone_and_samples() {
    let rig = Rig::player(false);
    assert!(Clip::parse(r#"{"name":"a","duration":1,"tracks":{"tail":{}}}"#, &rig).is_err());
    let json = r#"{"name":"a","duration":1,"tracks":{"head":{"rot":[{"t":0,"v":[0,0,0]},{"t":1,"v":[10,0,0],"ease":"linear"}]}}}"#;
    let clip = Clip::parse(json, &rig).expect("клип");
    let mut pose = rig.rest_pose();
    clip.apply(&rig, &mut pose, 0.5, 1., false);
    assert_eq!(pose.rot[rig.bone("head")], [5., 0., 0.]);
}

#[test]
fn builtin_clips_parse() {
    let rig = Rig::player(false);
    for (name, json) in crate::anim::BUILTIN {
        assert!(Clip::parse(json, &rig).is_ok(), "{name}");
    }
}

#[test]
fn outer_texels_get_side_walls() {
    use crate::skin::{Skin, Texture};
    let mesh = |alpha| {
        let mut pixels = vec![255; 64 * 64 * 4];
        // один тексель шляпы (лицевая грань)
        pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 0);
        pixels[(8 * 64 + 40) * 4 + 3] = alpha;
        let skin = Skin::new(Texture { width: 64, height: 64, pixels }, Some(false)).expect("скин");
        crate::mesh::Mesh::player(&Rig::player(false), &skin, false).quads.len()
    };
    // 2 подъячейки по высоте: по 2 боковых стенки у каждой + верх и низ.
    assert_eq!(mesh(255) - mesh(0), 6);
}

#[test]
fn library_poses_parse_and_do_not_self_intersect() {
    let rig = Rig::player(false);
    let mut bad = Vec::new();
    for (name, json) in crate::pose::LIBRARY {
        let clip = crate::pose::parse(json, &rig).expect(name);
        let mut pose = rig.rest_pose();
        clip.apply(&rig, &mut pose, 0., 1., false);
        let boxes = collide::body_boxes(&rig, &rig.skin_matrices(&pose, Xform::IDENTITY));
        // Замок рук - это касание по определению: допуск глубже.
        let limit = if *name == "arms_crossed" { 1.7 } else { 0.8 };
        let hits = collide::penetrations(&boxes, limit);
        if !hits.is_empty() {
            bad.push(format!("{name}: {hits:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn fingers_and_face_are_optional() {
    use crate::markup::Markup;
    use crate::mesh::Mesh;
    use crate::skin::{Skin, Texture};
    let rig = Rig::player(false);
    let mut skin = Skin::new(Texture { width: 128, height: 128, pixels: vec![255; 128 * 128 * 4] }, None).expect("2x");
    assert_eq!(skin.scale, 2);
    let plain = Mesh::player(&rig, &skin, false).quads.len();
    assert!(Mesh::player(&rig, &skin, true).quads.len() > plain);
    skin.markup = Some(Markup::parse(r#"{"version":1,"face":{"eye_l":{"rect":[13,12,2,1],"cover":[9,9]}}}"#).expect("разметка"));
    assert_eq!(Mesh::player(&rig, &skin, false).quads.len(), plain + 1);
    assert!(Markup::parse(r#"{"version":2}"#).is_err());
    let r = "[40,20,1,2],[41,20,1,2],[42,20,1,2],[43,20,1,2],[44,20,1,2]";
    skin.markup = Some(Markup::parse(&format!(r#"{{"version":1,"fingers":true,"finger_rects":{{"l":[{r}]}}}}"#)).expect("пальцы"));
    let uses_rect = Mesh::player(&rig, &skin, false).quads.iter().any(|q| q.rect == [44., 20., 45., 22.]);
    assert!(uses_rect, "большой палец берёт свой участок");
    assert!(Markup::parse(r#"{"version":1,"finger_rects":{"l":[[63,0,4,4],[0,0,1,1],[0,0,1,1],[0,0,1,1],[0,0,1,1]]}}"#).is_err());
    assert!(Markup::parse(r#"{"version":1,"face":{"eye_l":{"rect":[0,0,2,1],"cover":[9,9]}}}"#).is_err());
}

#[test]
fn ik_puts_the_hand_on_the_target() {
    let rig = Rig::player(false);
    for (target, pole) in [([1., 19., 4.], [1., -1., 0.]), ([8., 16., 4.], [1., 0., -1.]), ([6., 28., 2.], [1., -1., -1.])] {
        let mut pose = rig.rest_pose();
        pose.ik[0] = Some(crate::rig::HandIk { target, pole, weight: 1. });
        pose.rot[rig.bone("clavicle_l")] = [0., -15., 5.];
        let m = rig.skin_matrices(&pose, Xform::IDENTITY);
        let hand = m[rig.bone("hand_l")].point([6., 13., 0.]);
        assert!(math::len(math::sub(hand, target)) < 0.05, "{target:?} -> {hand:?}");
    }
    assert!(rig.bones.len() >= 83, "{}", rig.bones.len());
}

#[test]
fn cape_stays_outside_body_while_bending() {
    let rig = Rig::player(false);
    let mut pose = rig.rest_pose();
    let boxes = |pose: &crate::rig::Pose| {
        let m = rig.skin_matrices(pose, Xform::IDENTITY);
        (m[rig.bone("chest")], collide::body_boxes(&rig, &m))
    };
    let (anchor, b) = boxes(&pose);
    let mut cloth = Cloth::new(anchor, &b);
    for frame in 0..60 {
        pose.rot[rig.bone("spine1")] = [frame as f32 * 0.5, 0., 0.];
        pose.rot[rig.bone("thigh_l")] = [frame as f32, 0., 0.];
        let (anchor, b) = boxes(&pose);
        cloth.advance(1. / 30., anchor, &b);
        for node in cloth.nodes.iter().skip(crate::cloth::COLS) {
            for o in &b {
                let l = math::sub(o.frame.inverse_point(*node), o.center);
                assert!((0..3).any(|i| l[i].abs() > o.half[i]), "кадр {frame}: узел внутри {}", o.name);
            }
        }
    }
}
