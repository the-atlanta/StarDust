//! Программный растеризатор статичных слоёв.
//!
//! GPU-дружественный путь GPUI: каждый статичный слой один раз считается в
//! RGBA-буфер, кодируется в PNG и показывается элементом `img()`. На кадр
//! остаётся один квад вместо сотен `paint_path`, а загрузку текстуры в
//! sprite-атлас делает сам GPUI.

use std::sync::Arc;

use gpui::{Hsla, Image, ImageFormat, Rgba};


/// RGBA-изображение (8 бит на канал, straight alpha).
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Z-буфер (камерная глубина по пикселям) для настоящего 3D-окклюшн
    /// пути; обычный painter-путь его не использует.
    pub depth: Vec<f32>,
}

impl Bitmap {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
            depth: vec![f32::INFINITY; (width * height) as usize],
        }
    }

    /// Сплошная заливка (например, непрозрачный фон авроры).
    pub fn filled(width: u32, height: u32, color: [u8; 4]) -> Self {
        let mut bitmap = Self::new(width, height);
        for chunk in bitmap.pixels.chunks_exact_mut(4) {
            chunk.copy_from_slice(&color);
        }
        bitmap
    }

    /// Записать пиксель без смешивания.
    pub fn set(&mut self, x: u32, y: u32, color: [u8; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let index = ((y * self.width + x) * 4) as usize;
        self.pixels[index..index + 4].copy_from_slice(&color);
    }

    /// Наложить цвет источник-над-фоном (straight alpha).
    pub fn blend(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let source_alpha = color[3] as f32 / 255.;
        if source_alpha <= 0. {
            return;
        }
        let index = ((y as u32 * self.width + x as u32) * 4) as usize;
        let dst = &mut self.pixels[index..index + 4];
        let dst_alpha = dst[3] as f32 / 255.;
        let out_alpha = source_alpha + dst_alpha * (1. - source_alpha);
        if out_alpha <= 0. {
            return;
        }
        for channel in 0..3 {
            let src = color[channel] as f32;
            let dst_channel = dst[channel] as f32;
            dst[channel] = ((src * source_alpha
                + dst_channel * dst_alpha * (1. - source_alpha))
                / out_alpha)
                .round()
                .clamp(0., 255.) as u8;
        }
        dst[3] = (out_alpha * 255.).round() as u8;
    }
}

pub(crate) mod paint;
pub(crate) mod encode;
#[cfg(test)]
mod tests;
pub(crate) use encode::*;
