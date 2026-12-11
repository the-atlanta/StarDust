//! Текстуры скина (64x64, legacy 64x32, кратные им исходники) и плаща.

use std::path::Path;

use crate::markup::{palette, Markup};

#[derive(Clone)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Texture {
    pub fn load(path: &Path) -> Result<Self, String> {
        let image = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8();
        let (width, height) = image.dimensions();
        Ok(Self { width, height, pixels: image.into_raw() })
    }

    pub fn alpha(&self, x: u32, y: u32) -> u8 {
        self.pixels[((y * self.width + x) * 4 + 3) as usize]
    }
}

pub struct Skin {
    pub texture: Texture,
    /// Во сколько раз текстура крупнее 64 (UV всегда в сетке 64).
    pub scale: u32,
    pub legacy: bool,
    pub slim: bool,
    pub markup: Option<Markup>,
}

impl Skin {
    /// Скин с диска вместе с разметкой рядом и её исходником.
    pub fn load(path: &Path, slim: Option<bool>) -> Result<Self, String> {
        let markup = Markup::beside(path)?;
        let source = markup.as_ref().and_then(|m| m.source.as_ref());
        let file = source.map_or(path.to_path_buf(), |s| path.with_file_name(s));
        let mut skin = Self::new(Texture::load(&file)?, slim)?;
        skin.set_markup(markup);
        Ok(skin)
    }

    /// slim = None: определить по пустой колонке рук (только квадратные).
    pub fn new(mut texture: Texture, slim: Option<bool>) -> Result<Self, String> {
        let (w, h) = (texture.width, texture.height);
        let scale = w / 64;
        let legacy = h * 2 == w;
        if !(1..=16).contains(&scale) || w != scale * 64 || !(h == w || legacy) {
            return Err(format!("скин {w}x{h}: нужен 64x64 или 64x32 (или кратный им)"));
        }
        let center = |v: u32| v * scale + scale / 2;
        let slim = slim.unwrap_or_else(|| !legacy && (20..32).all(|y| texture.alpha(center(54), center(y)) == 0));
        // Старые скины с залитой областью шляпы: игра её не рисует.
        let hat = || (0..16 * scale).flat_map(move |y| (32 * scale..64 * scale).map(move |x| (x, y)));
        if legacy && hat().all(|(x, y)| texture.alpha(x, y) == 255) {
            for (x, y) in hat() {
                texture.pixels[((y * w + x) * 4 + 3) as usize] = 0;
            }
        }
        Ok(Self { texture, scale, legacy, slim: slim && !legacy, markup: None })
    }

    /// Разметка плюс её сплошные цвета в свободных текселях (0..8, 0).
    pub fn set_markup(&mut self, markup: Option<Markup>) {
        if let Some(face) = markup.as_ref().and_then(|m| m.face.as_ref()) {
            let s = self.scale;
            for (i, [r, g, b]) in palette(face).into_iter().enumerate() {
                for y in 0..s {
                    for x in i as u32 * s..(i as u32 + 1) * s {
                        let at = ((y * self.texture.width + x) * 4) as usize;
                        self.texture.pixels[at..at + 4].copy_from_slice(&[r, g, b, 255]);
                    }
                }
            }
        }
        self.markup = markup;
    }

    /// Альфа по координатам сетки 64.
    pub fn alpha(&self, u: f32, v: f32) -> u8 {
        self.texture.alpha((u * self.scale as f32) as u32, (v * self.scale as f32) as u32)
    }
}
