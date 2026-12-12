use super::*;

/// Поза для анимации в фазе `phase` (0..1) при повороте `yaw`.
pub fn animation_pose(kind: AnimationKind, phase: f32, yaw: f32) -> Pose {
    let mut pose = Pose {
        yaw,
        ..Default::default()
    };
    let wave = (phase * std::f32::consts::TAU).sin();
    match kind {
        AnimationKind::Idle => {
            pose.arm_left_x = wave * 2.;
            pose.arm_right_x = -wave * 2.;
            pose.head_yaw = wave * 3.;
            pose.bob = wave * 0.15;
        }
        AnimationKind::Show => {
            let envelope = (phase * std::f32::consts::PI).sin();
            pose.arm_left_x = -35. * envelope;
            pose.arm_right_x = -35. * envelope;
            pose.head_pitch = -6. * envelope;
            pose.bob = 0.4 * envelope;
        }
        AnimationKind::Wave => {
            pose.arm_right_z = -150. + wave * 18.;
            pose.arm_right_x = -15.;
            pose.head_yaw = -8.;
        }
        AnimationKind::Crouch => {
            pose.crouch = 1.;
            pose.leg_left_x = 35.;
            pose.leg_right_x = -35.;
            pose.body_x = 22.;
            pose.arm_left_x = -20.;
            pose.arm_right_x = -20.;
            pose.head_pitch = -10.;
        }
    }
    pose
}

// ── Публичные картинки ────────────────────────────────────────────

/// Аватар 42×42: передняя грань головы + слой шляпы/волос.
/// Повторяет FaceAvatar.tsx (HEAD_BASE [8,8,8,8], HEAD_HAT [40,8,8,8]).
pub fn render_avatar(texture: &SkinTexture) -> Arc<Image> {
    let mut bitmap = Bitmap::new(42, 42);
    // model/uv/SkinUV.ts: голова - inner front (8,8,8,8), шляпа - outer front (40,8,8,8).
    paint_flat_uv(&mut bitmap, mc_model::FaceUV { u1: 8., v1: 8., u2: 16., v2: 16. }, texture);
    paint_flat_uv(&mut bitmap, mc_model::FaceUV { u1: 40., v1: 8., u2: 48., v2: 16. }, texture);
    bitmap.to_image()
}

/// Плоский UV-прямоугольник в bitmap (для аватара): внутренний слой непрозрачный.
pub(crate) fn paint_flat_uv(bitmap: &mut Bitmap, region: mc_model::FaceUV, texture: &SkinTexture) {
    let w = (region.u2 - region.u1) as usize;
    let h = (region.v2 - region.v1) as usize;
    let cell_w = bitmap.width as f32 / w as f32;
    let cell_h = bitmap.height as f32 / h as f32;
    for j in 0..h {
        for i in 0..w {
            let [r, g, b, a] = texture.texel(region.u1 as usize + i, region.v1 as usize + j);
            // Как canvas2d-оригинал: прозрачные пропускаем, полупрозрачные
            // (линзы очков на шляпе) блендим по их alpha.
            if a == 0 {
                continue;
            }
            let x0 = i as f32 * cell_w;
            let y0 = j as f32 * cell_h;
            bitmap.fill_quad(
                [
                    (x0, y0),
                    (x0 + cell_w + 0.5, y0),
                    (x0 + cell_w + 0.5, y0 + cell_h + 0.5),
                    (x0, y0 + cell_h + 0.5),
                ],
                [r, g, b, a],
            );
        }
    }
}

/// Свечение-площадка 200×70: `radial-gradient(accent .5 → transparent 70%)`.
/// Пульсация (opacity/масштаб) - на стороне элемента в home.rs.
pub fn render_platform_glow(soft: bool) -> Arc<Image> {
    let mut bitmap = Bitmap::new(200, 70);
    let (cx, cy) = (100.0f32, 35.0f32);
    let (rx, ry) = (75.0f32, 17.0f32);
    for y in 0..bitmap.height {
        for x in 0..bitmap.width {
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            // dx, dy - в долях коробки 150x34; радиусы градиента в √2 больше неё.
            let inside = (dx * dx + dy * dy).sqrt();
            let f = inside / std::f32::consts::SQRT_2;
            if inside > 1. || f >= 0.7 {
                continue;
            }
            // Линейный спад альфы до 0 на 70% радиуса, как у CSS-стопа.
            let color = raster::color(crate::theme::accent_alpha(0.5 * (1. - f / 0.7)));
            bitmap.blend(x as i32, y as i32, color);
        }
    }
    // CSS `filter: blur(8px)` поверх радиального градиента - настоящий
    // box-blur в 3 прохода, а не «похожий градиент».
    if soft {
        bitmap.blur(8);
    }
    bitmap.to_image()
}

// ── Рендер модели: дословный порт @daidr (mc_model.rs) ────────────
