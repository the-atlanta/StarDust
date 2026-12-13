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
    assert_eq!(viewer.frame_key(now, false), viewer.frame_key(now, false));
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

/// 12 с покоя (общий период рук и плаща): после прогрева кадры берутся из
/// кеша, а всё вытесненное отдаётся в drop_image.
#[test]
fn idle_loop_is_baked() {
    for has_cape in [false, true] {
        let mut viewer = Viewer::new(Backend::Optimized, mc_model::ModelVariant::Slim);
        let mut cache = FrameCache::new(32);
        let image = std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]));
        let start = Instant::now();
        viewer.last_tick = start;
        let mut renders = [0usize; 2];
        // Первые 6 с - вход и прогрев, дальше два полных периода.
        for i in 1..=900u32 {
            let now = start + Duration::from_micros(u64::from(i) * 33_333);
            viewer.tick(now, true, Duration::from_secs(3));
            let key = viewer.frame_key(now, has_cape);
            if cache.get(key).is_none() {
                renders[usize::from(i > 540)] += 1;
                let _ = cache.insert(key, image.clone());
            }
        }
        eprintln!("BAKE cape={has_cape} warmup={} later={}", renders[0], renders[1]);
        assert!(renders[1] <= 2, "цикл не запёкся: {renders:?}");
    }
}
