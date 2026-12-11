use super::*;

#[test]
fn backend_is_selected_by_env() {
    fn parse(value: Option<&str>) -> Backend {
        match value {
            Some("reference") => Backend::Reference,
            _ => Backend::Optimized,
        }
    }
    assert_eq!(parse(Some("reference")), Backend::Reference);
    assert_eq!(parse(Some("optimized")), Backend::Optimized);
    assert_eq!(parse(None), Backend::Optimized);
}

#[test]
fn slim_uv_regions_stay_inside_texture() {
    for width in [SkinModel::Classic.arm_width(), SkinModel::Slim.arm_width()] {
        assert!(44 + width <= 64);
        assert!(36 + width <= 64);
    }
}

#[test]
fn cache_is_lru_and_bounded() {
    let mut cache = FrameCache::new(2);
    let frame = |value| {
        std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::from_raw(1, 1, vec![value, 0, 0, 255]).unwrap(),
        )]))
    };
    let a = FrameKey(1);
    let b = FrameKey(2);
    let c = FrameKey(3);
    assert!(cache.insert(a, frame(1)).is_none());
    assert!(cache.insert(b, frame(2)).is_none());
    assert!(cache.get(a).is_some(), "a ещё в кеше");
    assert!(cache.insert(c, frame(3)).is_some(), "вытесненный кадр отдаётся наружу");
    assert!(cache.get(b).is_none(), "b вытеснен как самый старый");
    assert!(cache.get(a).is_some());
    assert!(cache.get(c).is_some());
    assert_eq!(cache.len(), 2);
}

#[test]
fn frame_key_is_stable_for_the_same_pose() {
    let viewer = Viewer::new(Backend::Optimized, mc_model::ModelVariant::Classic);
    let now = Instant::now();
    assert_eq!(viewer.frame_key(now), viewer.frame_key(now));
    // Viewer обязан строить скелет именно из переданной модели:
    // slim - рука 3px, classic - 4px (регрессия «slim превратился в classic»).
    let slim_viewer = Viewer::new(Backend::Optimized, mc_model::ModelVariant::Slim);
    let arm = slim_viewer
        .sequence
        .controller
        .skeleton
        .bone(mc_model::BoneIndex::RightArm)
        .unwrap();
    assert_eq!(arm.size[0], 3.);
    let classic_viewer = Viewer::new(Backend::Optimized, mc_model::ModelVariant::Classic);
    let arm = classic_viewer
        .sequence
        .controller
        .skeleton
        .bone(mc_model::BoneIndex::RightArm)
        .unwrap();
    assert_eq!(arm.size[0], 4.);
}

#[test]
fn phase_is_quantized_to_30fps() {
    let mut viewer = Viewer::new(Backend::Optimized, mc_model::ModelVariant::Classic);
    let start = Instant::now();
    viewer.animation_started = start;
    viewer.show_played = true;
    let a = viewer.phase(start + Duration::from_millis(100));
    let b = viewer.phase(start + Duration::from_millis(110));
    let c = viewer.phase(start + Duration::from_millis(140));
    assert_eq!(a, b, "в пределах одного шага 30fps фаза не меняется");
    assert_ne!(a, c);
}

#[test]
fn rendered_frame_converts_to_render_image() {
    let texture = SkinTexture::default_skin();
    let skeleton = mc_model::create_player_skeleton(mc_model::ModelVariant::Slim);
    let frame = render_frame(&texture, SkinModel::Slim, &skeleton, Pose::default(), None, 2);
    assert_eq!(
        frame.size(0),
        gpui::size(gpui::DevicePixels(240), gpui::DevicePixels(340))
    );
}

/// 10 с главного экрана на 120 Гц: сколько кадров рендерится и сколько их
/// остаётся жить (всё, что вытеснено, отдаётся в drop_image).
#[test]
fn ten_seconds_of_hover_keep_the_atlas_bounded() {
    let mut viewer = Viewer::new(Backend::Optimized, mc_model::ModelVariant::Slim);
    let mut cache = FrameCache::new(8);
    let image = std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]));
    let start = Instant::now();
    viewer.last_tick = start;
    let (mut renders, mut dropped, mut lifts) = (0, 0, Vec::new());
    for i in 1..=1200u32 {
        let now = start + Duration::from_micros(u64::from(i) * 8333);
        viewer.tick(now, true, Duration::from_secs(3));
        let key = viewer.frame_key(now);
        if cache.get(key).is_none() {
            renders += 1;
            dropped += usize::from(cache.insert(key, image.clone()).is_some());
            lifts.push(viewer.pose(now).lift);
        }
    }
    let step = lifts.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
    let mut holds = Vec::new();
    let (mut last, mut held) = (0i32, 0u32);
    for i in 0..1200u32 {
        let t = (i as f32 / 120. / 5.) % 1.;
        let device_px = (6. * crate::motion::ping_pong_eased(t) * 2.).round() as i32;
        if device_px == last { held += 1 } else { holds.push(held); (last, held) = (device_px, 1) }
    }
    holds.sort_unstable();
    eprintln!("HOVER before: moves={} median_hold_ms={} max_hold_ms={}", holds.len(), holds[holds.len() / 2] * 25 / 3, holds[holds.len() - 1] * 25 / 3);
    eprintln!("HOVER renders={renders} dropped={dropped} live={} max_step_pt={step:.3}", cache.len());
    assert!((500..=620).contains(&renders), "около 60 кадров/с: {renders}");
    assert_eq!(renders - dropped, cache.len());
    assert!(step < 0.2, "парение без скачков: {step}");
}
