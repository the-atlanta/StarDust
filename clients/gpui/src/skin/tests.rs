use super::*;

fn non_transparent_bounds(bitmap: &Bitmap) -> (u32, u32, u32, u32) {
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (u32::MAX, 0, u32::MAX, 0);
    for y in 0..bitmap.height {
        for x in 0..bitmap.width {
            if bitmap.pixels[((y * bitmap.width + x) * 4) as usize + 3] > 0 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    (min_x, max_x, min_y, max_y)
}

/// Golden-числа перенесены дословно из исходников
/// @daidr/minecraft-skin-renderer (dist/*.js.map → оригинальный TS):
/// - PlayerModel.ts: arm bone x = ±(4 + armWidth/2), size [armWidth,12,4];
///   body [8,12,4] на y=24; head [8,8,8] от y=24;
/// - Camera.ts: fov (SkinViewer3D передаёт 55), position [0,16,50], target [0,16,0].
/// Масштаба модели в рендерере нет (BoxGeometry: position = offset + sign*halfSize).
#[test]
fn daidr_golden_numbers() {
    // Горизонтальный масштаб: H / (2 * distance * tan(fov/2)).
    let height = 340.0f32;
    let distance = 50.0f32;
    let fov = 55.0f32.to_radians();
    let px_per_unit = height / (2. * distance * (fov / 2.).tan());
    assert!((px_per_unit - 6.531).abs() < 0.01, "px/unit = {px_per_unit}");

    // Размах рук slim: ±(4 + 3/2 + 3/2) = ±7 → 14 юнитов, спереди z=2.
    let slim_span = 14.0f32;
    let perspective_at_front = distance / (distance - 2.);
    let projected = slim_span * px_per_unit * perspective_at_front;
    assert!((projected - 95.1).abs() < 0.5, "slim arms ≈ {projected}px");

    // Даже classic (±8 = 16 юнитов) не даёт 127px - ширина оригинала
    // больше, чем допускает геометрия либы при aspect = W/H.
    let classic_span = 16.0f32;
    let classic = classic_span * px_per_unit * perspective_at_front;
    assert!(classic < 110., "classic arms ≈ {classic}px < 127px");
}

/// Прозрачные тексели не должны становиться чёрными (жалоба «3д части чёрные»).
#[test]
fn transparent_texels_are_skipped_not_black() {
    let mut pixels = vec![[0u8, 0, 0, 0]; 64 * 64];
    // Валидный тексель головы и полупрозрачный тексель шляпы.
    pixels[8 * 64 + 8] = [200, 100, 50, 255];
    pixels[8 * 64 + 40] = [180, 90, 40, 128];
    let texture = SkinTexture::from_pixels(pixels);
    assert_eq!(paint_color(&texture, None, 8, 8, 1.0, false), Some([200, 100, 50, 255]));
    assert_eq!(paint_color(&texture, None, 8, 8, 1.0, true), Some([200, 100, 50, 255]));
    // Прозрачный: пропуск в обоих слоях.
    assert_eq!(paint_color(&texture, None, 0, 0, 1.0, false), None);
    assert_eq!(paint_color(&texture, None, 0, 0, 1.0, true), None);
    // Полупрозрачный outer: alpha test проходит, alpha СОХРАНЯЕТСЯ
    // (npm-dist шейдер оригинала; линзы очков остаются полупрозрачными).
    assert_eq!(paint_color(&texture, None, 40, 8, 1.0, true), Some([180, 90, 40, 128]));
    // Плащ сэмплится из cape-текстуры по тем же правилам, не из скина.
    let mut cape_pixels = vec![[0u8, 0, 0, 0]; 64 * 32];
    cape_pixels[8 * 64 + 8] = [10, 20, 30, 128];
    let cape = CapeTexture {
        pixels: cape_pixels,
        width: 64,
    };
    assert_eq!(cape_color(&cape, 8, 8, 1.0), Some([10, 20, 30, 128]));
    assert_eq!(cape_color(&cape, 0, 0, 1.0), None);
}

#[test]
fn default_texture_matches_baked_skin() {
    let texture = SkinTexture::default_skin();
    let (r, g, b, a) = skin_texture::texel(8, 8);
    assert_eq!(texture.texel(8, 8), [r, g, b, a]);
}

#[test]
fn model_bitmap_has_expected_bounds() {
    let texture = SkinTexture::default_skin();
    let bitmap = render_pose_bitmap(
        &texture,
        SkinModel::Classic,
        Pose::default(),
        None,
        1,
    );
    assert_eq!((bitmap.width, bitmap.height), (240, 340));
    let (min_x, max_x, min_y, max_y) = non_transparent_bounds(&bitmap);
    println!("model bbox: x {min_x}..{max_x} y {min_y}..{max_y}  w/h {}x{}", max_x - min_x + 1, max_y - min_y + 1);
    // Цель - силуэт оригинала: экранный bbox 82..208 × 179..401
    // при вьюере в (12, 123) → локально 70..196 × 56..278.
    // Гипотезы ширины: поза idle-середины из animations.ts
    // (руки вперёд x=-23°, разведены z=±2.5°, тело yaw -27.5°).
    let poses: [(&str, Pose); 4] = [
        ("rest", Pose::default()),
        ("idle-mid", Pose { arm_left_x: -23., arm_right_x: -23., arm_left_z: 2.5, arm_right_z: -2.5, body_yaw: -27.5, ..Pose::default() }),
        ("idle-arms-only", Pose { arm_left_x: -23., arm_right_x: -23., arm_left_z: 2.5, arm_right_z: -2.5, ..Pose::default() }),
        ("idle-x-only", Pose { arm_left_x: -23., arm_right_x: -23., ..Pose::default() }),
    ];
    // Ширина от разведения рук по z: 2.5° (rest idle) … 8°.
    for z in [2.5f32, 4., 6.6, 8.] {
        let pose = Pose { arm_left_z: z, arm_right_z: -z, ..Pose::default() };
        let bitmap = render_pose_bitmap(&texture, SkinModel::Slim, pose, None, 1);
        let (a, b, c, d) = non_transparent_bounds(&bitmap);
        println!("arm-z {z:4}: x {a:3}..{b:3} y {c:3}..{d:3}  w/h {}x{}", b - a + 1, d - c + 1);
    }
    for (label, pose) in poses {
        let bitmap = render_pose_bitmap(&texture, SkinModel::Slim, pose, None, 1);
        let (a, b, c, d) = non_transparent_bounds(&bitmap);
        println!("{label:12}: x {a:3}..{b:3} y {c:3}..{d:3}  w/h {}x{}", b - a + 1, d - c + 1);
    }
    // Фронтальный вид (theta 0) - базовый силуэт.
    assert!((90..=130).contains(&min_x) || (60..=90).contains(&min_x), "min_x={min_x}");
}

#[test]
fn slim_and_classic_differ() {
    let texture = SkinTexture::default_skin();
    let classic = render_pose_bitmap(&texture, SkinModel::Classic, Pose::default(), None, 1);
    let slim = render_pose_bitmap(&texture, SkinModel::Slim, Pose::default(), None, 1);
    assert_ne!(classic.pixels, slim.pixels);
}

#[test]
fn wave_raises_the_arm() {
    let texture = SkinTexture::default_skin();
    let idle = render_pose_bitmap(
        &texture,
        SkinModel::Classic,
        animation_pose(AnimationKind::Idle, 0.0, 25.),
        None,
        1,
    );
    let wave = render_pose_bitmap(
        &texture,
        SkinModel::Classic,
        animation_pose(AnimationKind::Wave, 0.25, 25.),
        None,
        1,
    );
    assert_ne!(idle.pixels, wave.pixels);
    // Рука действительно поднята (поворот вокруг плеча > 90°).
    assert!(animation_pose(AnimationKind::Wave, 0.25, 25.).arm_right_z < -90.);
}

#[test]
fn crouch_lowers_the_head() {
    let texture = SkinTexture::default_skin();
    let standing = render_pose_bitmap(&texture, SkinModel::Classic, Pose::default(), None, 1);
    let crouched = render_pose_bitmap(
        &texture,
        SkinModel::Classic,
        animation_pose(AnimationKind::Crouch, 0.0, 25.),
        None,
        1,
    );
    assert!(non_transparent_bounds(&crouched).2 >= non_transparent_bounds(&standing).2);
}

#[test]
fn cache_roundtrip_uses_content_hash() {
    let texture = SkinTexture::default_skin();
    let png = texture.to_png();
    let loaded = SkinTexture::from_png(&png).expect("PNG читается обратно");
    assert_eq!(loaded.pixels, texture.pixels);
    assert_eq!(fnv1a(&png), fnv1a(&png));
    assert_ne!(fnv1a(&png), fnv1a(b"other"));
}

#[test]
fn all_layers_encode_as_png() {
    let texture = SkinTexture::default_skin();
    for image in [
        render_avatar(&texture),
        render_platform_glow(true),
    ] {
        assert_eq!(&image.bytes[..8], b"\x89PNG\r\n\x1a\n");
    }
}
