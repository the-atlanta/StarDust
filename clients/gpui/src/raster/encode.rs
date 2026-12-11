use super::*;

impl Bitmap {
    /// Усредняющее уменьшение в `factor` раз - сглаживание суперсэмплинга.
    pub fn downsample(&self, factor: u32) -> Self {
        let factor = factor.max(1);
        let width = self.width / factor;
        let height = self.height / factor;
        let mut out = Self::new(width, height);
        let samples = (factor * factor) as u32;
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0u32; 4];
                for dy in 0..factor {
                    for dx in 0..factor {
                        let index =
                            (((y * factor + dy) * self.width + (x * factor + dx)) * 4) as usize;
                        for channel in 0..4 {
                            sum[channel] += self.pixels[index + channel] as u32;
                        }
                    }
                }
                let index = ((y * width + x) * 4) as usize;
                for channel in 0..4 {
                    out.pixels[index + channel] = (sum[channel] / samples) as u8;
                }
            }
        }
        out
    }

    /// PNG для GPUI (`img()` декодирует его через `ImageFormat::Png`).
    pub fn encode_png(&self) -> Vec<u8> {
        use image::ImageEncoder as _;
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                &self.pixels,
                self.width,
                self.height,
                image::ExtendedColorType::Rgba8,
            )
            .expect("PNG в памяти кодируется всегда");
        bytes
    }

    /// Готовый источник для элемента `img()`.
    pub fn to_image(&self) -> Arc<Image> {
        Arc::new(Image::from_bytes(ImageFormat::Png, self.encode_png()))
    }
}

/// Цвет GPUI (`Hsla` или `Rgba`) → байты RGBA.
pub fn color(value: impl Into<Hsla>) -> [u8; 4] {
    let rgba = Rgba::from(value.into());
    [
        (rgba.r * 255.).round().clamp(0., 255.) as u8,
        (rgba.g * 255.).round().clamp(0., 255.) as u8,
        (rgba.b * 255.).round().clamp(0., 255.) as u8,
        (rgba.a * 255.).round().clamp(0., 255.) as u8,
    ]
}

/// Линейная интерполяция RGBA (sRGB, как в CSS).
pub fn lerp(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let t = t.clamp(0., 1.);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
        (a[3] as f32 + (b[3] as f32 - a[3] as f32) * t).round() as u8,
    ]
}

/// Композиция `src over dst` (straight alpha).
pub fn over(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as f32 / 255.;
    let da = dst[3] as f32 / 255.;
    let oa = sa + da * (1. - sa);
    if oa <= 0. {
        return [0, 0, 0, 0];
    }
    let mut out = [0u8; 4];
    for channel in 0..3 {
        out[channel] = ((src[channel] as f32 * sa
            + dst[channel] as f32 * da * (1. - sa))
            / oa)
            .round()
            .clamp(0., 255.) as u8;
    }
    out[3] = (oa * 255.).round() as u8;
    out
}
