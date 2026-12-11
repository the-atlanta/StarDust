use super::*;

/// Определение slim по СЫРЫМ пикселям (vendor `detectSlimModel`):
/// колонка x=46 в левом внутреннем рукаве прозрачна у slim.
/// Важно: вызывать ДО `make_inner_parts_opaque` — нормализация
/// закрашивает эту колонку в непрозрачную и признак теряется.
pub(crate) fn detect_slim_raw(pixels: &[(u8, u8, u8, u8)], width: usize, height: usize) -> bool {
    if width == 0 || height < 12 || pixels.len() < width * height {
        return false;
    }
    let scale = width as f32 / 64.;
    let x = (46. * scale).round() as usize;
    let y0 = height - (12. * height as f32 / 64.).round() as usize;
    (y0..height).all(|y| pixels[y * width + x].3 == 0)
}

/// Нормализация сырого скина так же, как в `load_runtime_skin`
/// (для сравнения с уже нормализованной текстурой из кеша).
pub(crate) fn normalize_raw_pixels(
    mut pixels: Vec<(u8, u8, u8, u8)>,
    width: usize,
    height: usize,
) -> Option<Vec<(u8, u8, u8, u8)>> {
    if (width, height) == (64, 64) {
        make_inner_parts_opaque(&mut pixels);
        Some(pixels)
    } else if (width, height) == (64, 32) {
        Some(normalize_legacy(pixels))
    } else {
        None
    }
}

pub(crate) const OPAQUE_INNER_PARTS: [(usize, usize, usize, usize); 3] =
    [(0, 0, 32, 16), (0, 16, 64, 32), (16, 48, 48, 64)];

pub(crate) fn make_inner_parts_opaque(pixels: &mut [(u8, u8, u8, u8)]) {
    for &(x1, y1, x2, y2) in &OPAQUE_INNER_PARTS {
        for y in y1..y2 {
            for x in x1..x2 {
                if let Some(px) = pixels.get_mut(y * WIDTH + x) {
                    px.3 = 255;
                }
            }
        }
    }
}

/// Зеркальное копирование граней legacy 64×32 → 64×64 (таблица из
/// `old_source/launcher/src/skinNormalize.ts`).
pub(crate) const LEGACY_FACE_COPY: [(i32, i32, i32, i32, usize, usize); 12] = [
    (4, 16, 16, 32, 4, 4),
    (8, 16, 16, 32, 4, 4),
    (0, 20, 24, 32, 4, 12),
    (4, 20, 16, 32, 4, 12),
    (8, 20, 8, 32, 4, 12),
    (12, 20, 16, 32, 4, 12),
    (44, 16, -8, 32, 4, 4),
    (48, 16, -8, 32, 4, 4),
    (40, 20, 0, 32, 4, 12),
    (44, 20, -8, 32, 4, 12),
    (48, 20, -16, 32, 4, 12),
    (52, 20, -8, 32, 4, 12),
];

pub(crate) fn normalize_legacy(top: Vec<(u8, u8, u8, u8)>) -> Vec<(u8, u8, u8, u8)> {
    let mut out = vec![(0u8, 0u8, 0u8, 0u8); WIDTH * HEIGHT];
    out[..32 * WIDTH].copy_from_slice(&top[..32 * WIDTH]);
    for &(x, y, off_x, off_y, rw, rh) in &LEGACY_FACE_COPY {
        for row in 0..rh {
            for col in 0..rw {
                let src = top[(y as usize + row) * WIDTH + (x as usize + col)];
                let dst_x = x + off_x + (rw - 1 - col) as i32;
                let dst_y = y + off_y + row as i32;
                if dst_x >= 0 && dst_y >= 0 {
                    out[dst_y as usize * WIDTH + dst_x as usize] = src;
                }
            }
        }
    }
    // Notch transparency hack: полностью непрозрачная «шляпа» → прозрачная.
    let hat_opaque = (0..32usize)
        .all(|y| (32..64usize).all(|x| out[y * WIDTH + x].3 >= 128));
    if hat_opaque {
        for y in 0..32 {
            for x in 32..64 {
                out[y * WIDTH + x].3 = 0;
            }
        }
    }
    make_inner_parts_opaque(&mut out);
    out
}
