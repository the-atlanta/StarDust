//! Фон «Аврора»: один раз растеризуется в RGBA-изображение.
//!
//! Повторяет `Aurora.tsx` и блок `.aurora` из `styles.css`: радиальный
//! градиент неба, две туманности и три звездо-поля (детерминированный
//! mulberry32). Раньше это рисовалось десятками путей каждый кадр; теперь
//! считается один раз при старте и показывается одним `img()`.

use std::sync::Arc;

use gpui::{Image, Pixels, Size};

use crate::{
    raster::{self, Bitmap},
    theme,
};

/// Растеризовать аврору под размер окна (координаты - как vw/vh в CSS).
///
/// Воспринимаемая скорость: градиент рисуется в половинном разрешении
/// (это плавный градиент - визуально не отличается), а результат кешируется
/// на диск по размеру окна: повторные запуски декодируют PNG вместо
/// пересчёта каждого пикселя (в debug это ~1.9с на каждый старт).
pub fn render_aurora(size: Size<Pixels>) -> Arc<Image> {
    let width = f32::from(size.width).round().max(1.) as u32;
    let height = f32::from(size.height).round().max(1.) as u32;

    let (look, accent) = theme::appearance();
    let custom = if accent == 2 { format!("-{:06x}", theme::custom_hex()) } else { String::new() };
    let name = format!("aurora2-{width}x{height}-{look}{accent}{custom}.png");
    let cache_path = crate::skin::cache_dir().join(name);
    if let Ok(bytes) = std::fs::read(&cache_path) {
        if let Ok(decoded) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png) {
            if decoded.width() == width / 2 && decoded.height() == height / 2 {
                return Arc::new(Image::from_bytes(gpui::ImageFormat::Png, bytes));
            }
        }
    }

    let png = aurora_bitmap((width / 2).max(1), (height / 2).max(1)).encode_png();
    if std::fs::create_dir_all(cache_path.parent().unwrap_or(std::path::Path::new("."))).is_ok() {
        let _ = std::fs::write(&cache_path, &png);
    }
    Arc::new(Image::from_bytes(gpui::ImageFormat::Png, png))
}

fn aurora_bitmap(width: u32, height: u32) -> Bitmap {
    let w = width as f32;
    let h = height as f32;
    let mut bitmap = Bitmap::new(width, height);

    // radial-gradient(120% 120% at 50% -10%, aurora-top 0%, bg 45%, bg-deep 100%)
    let sky = [
        (0.0f32, raster::color(theme::aurora_top())),
        (0.45, raster::color(theme::bg())),
        (1.0, raster::color(theme::bg_deep())),
    ];
    let amoled = theme::appearance().0 == 1;
    // .aurora__nebula--left: accent .16 → transparent 70%
    let nebula_left = [
        (0.0f32, raster::color(if amoled { theme::white_alpha(0.05) } else { theme::accent_alpha(0.16) })),
        (0.7, raster::color(theme::accent_alpha(0.0))),
        (1.0, raster::color(theme::accent_alpha(0.0))),
    ];
    // .aurora__nebula--right: #b6a9ff .14 → transparent 70%
    let violet = raster::color(gpui::rgba(if amoled { 0x808080ff } else { 0xb6a9ffff }));
    let nebula_right = [
        (0.0f32, [violet[0], violet[1], violet[2], 36]),
        (0.7, [violet[0], violet[1], violet[2], 0]),
        (1.0, [violet[0], violet[1], violet[2], 0]),
    ];

    // Таблицы на 257 уровней: убираем интерполяцию стопов из цикла по пикселям.
    let lut = |stops: &[(f32, [u8; 4])]| -> Vec<[u8; 4]> {
        (0..=256).map(|i| sample(stops, i as f32 / 256.)).collect()
    };
    let sky_lut = lut(&sky);
    let left_lut = lut(&nebula_left);
    let right_lut = lut(&nebula_right);

    for y in 0..height {
        for x in 0..width {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            let index = |f: f32| ((f.clamp(0., 1.) * 256.) as usize).min(256);
            let mut color = sky_lut[index(ellipse_f(px, py, w * 0.5, -h * 0.1, w * 0.6, h * 0.6))];
            color = raster::over(
                left_lut[index(ellipse_f(px, py, w * 0.12, h * 0.78, w * 0.55, h * 0.40))],
                color,
            );
            color = raster::over(
                right_lut[index(ellipse_f(px, py, w * 0.88, h * 0.22, w * 0.45, h * 0.35))],
                color,
            );

            bitmap.set(x, y, color);
        }
    }

    if !amoled {
        paint_stars(&mut bitmap);
    }
    bitmap
}

/// Нормированное расстояние до центра эллипса (0 в центре, 1 на границе).
fn ellipse_f(x: f32, y: f32, cx: f32, cy: f32, rx: f32, ry: f32) -> f32 {
    let dx = (x - cx) / rx.max(1.);
    let dy = (y - cy) / ry.max(1.);
    (dx * dx + dy * dy).sqrt()
}

/// Цвет CSS-стопа на доле `f` (линейная интерполяция между стопами).
fn sample(stops: &[(f32, [u8; 4])], f: f32) -> [u8; 4] {
    let f = f.clamp(0., 1.);
    let mut prev_at = stops[0].0;
    let mut prev_color = stops[0].1;
    for &(at, color) in &stops[1..] {
        if f <= at {
            let span = at - prev_at;
            let t = if span <= f32::EPSILON {
                1.
            } else {
                (f - prev_at) / span
            };
            return raster::lerp(prev_color, color, t);
        }
        prev_at = at;
        prev_color = color;
    }
    stops[stops.len() - 1].1
}

// ── Звёздные поля (тот же mulberry32, что в Aurora.tsx) ────────────

struct Star {
    x: f32,
    y: f32,
    size: f32,
    opacity: f32,
}

fn mulberry32(seed: u32) -> impl FnMut() -> f32 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61)) ^ t;
        (t ^ (t >> 14)) as f64 as f32 / 4294967296.
    }
}

fn make_stars(count: usize, seed: u32) -> Vec<Star> {
    let mut rnd = mulberry32(seed);
    (0..count)
        .map(|_| {
            let x = (rnd() * 10000.).round() / 100.;
            let y = (rnd() * 10000.).round() / 100.;
            let size = if rnd() < 0.85 { 1. } else { 2. };
            let opacity = 0.25 + rnd() * 0.5;
            Star { x, y, size, opacity }
        })
        .collect()
}

fn paint_stars(bitmap: &mut Bitmap) {
    let w = bitmap.width as f32;
    let h = bitmap.height as f32;
    let layers = [
        (90usize, 0x5d2b8u32, [210, 214, 235, 128]),
        (45, 0x1e9f3, [190, 205, 255, 140]),
        (14, 0x77aa2, [233, 236, 250, 191]),
    ];
    for (count, seed, color) in layers {
        for star in make_stars(count, seed) {
            let cx = star.x / 100. * w;
            let cy = star.y / 100. * h;
            // Холст вдвое меньше окна: CSS-размеры (точка 1px + spread) делим на два.
            let core = (0.5 + star.size / 2.) / 2.;
            let blur = star.opacity / 2.;
            let reach = core + blur * 2. + 1.;
            for dy in -(reach.ceil() as i32)..=(reach.ceil() as i32) {
                for dx in -(reach.ceil() as i32)..=(reach.ceil() as i32) {
                    let distance = ((dx * dx + dy * dy) as f32).sqrt();
                    let falloff = if blur > 0.01 {
                        ((core + blur - distance) / (2. * blur)).clamp(0., 1.)
                    } else if distance <= core {
                        1.
                    } else {
                        0.
                    };
                    if falloff <= 0. {
                        continue;
                    }
                    let alpha = color[3] as f32 * falloff;
                    bitmap.blend(
                        cx as i32 + dx,
                        cy as i32 + dy,
                        [color[0], color[1], color[2], alpha as u8],
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aurora_is_opaque_and_darker_towards_the_bottom() {
        let bitmap = aurora_bitmap(120, 80);
        let alpha_at = |x: u32, y: u32| bitmap.pixels[((y * bitmap.width + x) * 4 + 3) as usize];
        assert_eq!(alpha_at(60, 5), 255, "фон полностью непрозрачный");

        // Верхняя точка ближе к центру радиального градиента - светлее низа.
        let luma = |x: u32, y: u32| {
            let i = ((y * bitmap.width + x) * 4) as usize;
            bitmap.pixels[i] as u32 + bitmap.pixels[i + 1] as u32 + bitmap.pixels[i + 2] as u32
        };
        assert!(luma(60, 5) > luma(60, 75));
    }

    #[test]
    fn stars_are_deterministic() {
        let a = make_stars(10, 0x5d2b8);
        let b = make_stars(10, 0x5d2b8);
        assert_eq!(a.len(), b.len());
        for (left, right) in a.iter().zip(b.iter()) {
            assert_eq!((left.x, left.y), (right.x, right.y));
        }
    }

    #[test]
    fn renders_png() {
        let image = render_aurora(gpui::size(gpui::px(32.), gpui::px(20.)));
        assert_eq!(&image.bytes[..8], b"\x89PNG\r\n\x1a\n");
    }
}
