//! Шрифт Minecraft из ассетов установленного клиента: bitmap-провайдеры из
//! jar и unihex (unifont) из объектов ассетов. Своих шрифтов ядро не везёт.

mod load;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::error::{DomainError, ErrorKind, Result};

#[cfg(test)]
mod tests;

/// Пиксели глифа в долях игрового пикселя: unifont рисуется вдвое мельче.
#[derive(Clone, Default)]
pub struct Glyph {
    /// Точки (x, y) от левого верхнего угла строки, в половинах пикселя.
    pub dots: Vec<(u16, u16)>,
    /// Сторона точки в половинах пикселя.
    pub dot: u16,
    /// Сдвиг пера в половинах пикселя.
    pub advance: u16,
}

pub struct Run {
    pub text: String,
    pub color: [u8; 3],
    pub end_color: Option<[u8; 3]>,
}

const MAX_CHARS: usize = 160;
/// Высота строки с тенью, игровые пиксели.
const LINE: u32 = 10;

#[derive(Clone)]
pub struct GameFont {
    data_dir: PathBuf,
    glyphs: Arc<Mutex<Option<Arc<HashMap<char, Glyph>>>>>,
}

impl GameFont {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir, glyphs: Arc::default() }
    }

    pub async fn render(&self, runs: Vec<Run>, scale: u32) -> Result<Vec<u8>> {
        let font = self.clone();
        tokio::task::spawn_blocking(move || {
            let glyphs = font.glyphs()?;
            Ok(draw(&glyphs, &runs, scale.clamp(2, 8) / 2 * 2))
        })
        .await
        .map_err(|_| unavailable())?
    }

    fn glyphs(&self) -> Result<Arc<HashMap<char, Glyph>>> {
        let mut slot = self.glyphs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(glyphs) = &*slot {
            return Ok(glyphs.clone());
        }
        let glyphs = Arc::new(load::glyphs(&self.data_dir).ok_or_else(unavailable)?);
        *slot = Some(glyphs.clone());
        Ok(glyphs)
    }
}

fn unavailable() -> DomainError {
    DomainError::new(ErrorKind::NotFound, "render.font_unavailable", false)
}

/// Строка с тенью, как в чате игры, на прозрачном фоне. `scale` чётный.
fn draw(glyphs: &HashMap<char, Glyph>, runs: &[Run], scale: u32) -> Vec<u8> {
    let half = scale / 2;
    let mut placed = Vec::new();
    let (mut pen, mut left) = (0u32, MAX_CHARS);
    for run in runs {
        let count = run.text.chars().take(left).count();
        for (i, c) in run.text.chars().take(left).enumerate() {
            // Вариантный селектор эмодзи в игре не рисуется.
            if c == '\u{fe0f}' {
                continue;
            }
            let Some(glyph) = glyphs.get(&c).or_else(|| glyphs.get(&'?')) else { continue };
            let color = match run.end_color {
                Some(end) if count > 1 => {
                    let t = i as f32 / (count - 1) as f32;
                    std::array::from_fn(|n| {
                        (f32::from(run.color[n]) * (1. - t) + f32::from(end[n]) * t).round() as u8
                    })
                }
                _ => run.color,
            };
            placed.push((pen, glyph, color));
            pen += u32::from(glyph.advance);
        }
        left -= count;
    }
    let width = (pen * half + scale).max(1);
    let height = LINE * scale;
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    // Сначала все тени, потом буквы поверх.
    for (offset, shade) in [(scale, 4u8), (0, 1u8)] {
        for (x, glyph, color) in &placed {
            let side = u32::from(glyph.dot) * half;
            for (dx, dy) in &glyph.dots {
                let left = (x + u32::from(*dx)) * half + offset;
                let top = u32::from(*dy) * half + offset;
                for y in top..(top + side).min(height) {
                    for x in left..(left + side).min(width) {
                        let at = ((y * width + x) * 4) as usize;
                        pixels[at..at + 4].copy_from_slice(&[
                            color[0] / shade,
                            color[1] / shade,
                            color[2] / shade,
                            255,
                        ]);
                    }
                }
            }
        }
    }
    crate::assets::png::encode_rgba(width, height, &pixels)
}
