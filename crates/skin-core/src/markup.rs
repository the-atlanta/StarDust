//! Разметка рядом со скином: `<имя>.skinmarkup.json`. Координаты - в сетке
//! 64x64. Нет файла - скин рендерится как обычно; битый файл - ошибка.

use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const VERSION: u32 = 1;

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Markup {
    pub version: u32,
    #[serde(default)]
    pub face: Option<Face>,
    #[serde(default)]
    pub fingers: bool,
    /// Свои участки текстуры для пальцев; без них палец берёт долю руки.
    #[serde(default)]
    pub finger_rects: Option<FingerRects>,
    /// Исходник высокого разрешения (64*N), путь относительно разметки.
    #[serde(default)]
    pub source: Option<PathBuf>,
}

/// По руке: finger1..4, затем большой; [u, v, ширина, высота].
#[derive(Deserialize, Debug, Default)]
#[serde(deny_unknown_fields, default)]
pub struct FingerRects {
    pub l: Option<[[f32; 4]; 5]>,
    pub r: Option<[[f32; 4]; 5]>,
}

/// _l / _r - левая и правая стороны персонажа (в текстуре - наоборот).
#[derive(Deserialize, Debug, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Face {
    pub eye_l: Option<Feature>,
    pub eye_r: Option<Feature>,
    pub brow_l: Option<Feature>,
    pub brow_r: Option<Feature>,
    pub mouth: Option<Feature>,
    pub cheek_l: Option<Cheek>,
    pub cheek_r: Option<Cheek>,
    /// Надутый ротик: скрыт, появляется pos pout [0,0,0.17].
    pub pout: Option<Pout>,
    /// Цвет линии ресниц на закрытом веке.
    pub lash: Option<[u8; 3]>,
}

#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Cheek {
    pub rect: [f32; 4],
    /// Тексель кожи для купола щеки.
    pub cover: [f32; 2],
    /// Цвет румянца (появляется pos blush_* [0,0,0.17]).
    #[serde(default)]
    pub blush: Option<[u8; 3]>,
}

#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Pout {
    pub rect: [f32; 4],
    pub paint: [u8; 3],
}

/// Сплошные цвета лица. Кладутся в неиспользуемые тексели (0..8, 0).
pub fn palette(face: &Face) -> Vec<[u8; 3]> {
    let mut out: Vec<[u8; 3]> = Vec::new();
    let colors = [face.lash, face.pout.map(|p| p.paint), face.cheek_l.and_then(|c| c.blush), face.cheek_r.and_then(|c| c.blush)];
    for color in colors.into_iter().flatten() {
        if !out.contains(&color) {
            out.push(color);
        }
    }
    out
}

#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    /// [u, v, ширина, высота] внутри передней грани головы (8,8)-(16,16).
    pub rect: [f32; 4],
    /// Тексель с цветом кожи: им закрывается место черты и рисуется веко.
    pub cover: [f32; 2],
    /// Только для рта: тексель "внутри рта".
    #[serde(default)]
    pub inside: Option<[f32; 2]>,
}

impl Markup {
    pub fn parse(json: &str) -> Result<Self, String> {
        let markup: Markup = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if markup.version != VERSION {
            return Err(format!("version {}: поддерживается {VERSION}", markup.version));
        }
        if let Some(f) = &markup.face {
            for feature in [f.eye_l, f.eye_r, f.brow_l, f.brow_r, f.mouth].into_iter().flatten() {
                let [u, v, w, h] = feature.rect;
                if !(w >= 1. && h >= 1. && u >= 8. && v >= 8. && u + w <= 16. && v + h <= 16.) {
                    return Err(format!("rect {:?} вне передней грани головы", feature.rect));
                }
                let texels = [Some(feature.cover), feature.inside];
                if texels.into_iter().flatten().any(|[u, v]| !(0. ..64.).contains(&u) || !(0. ..64.).contains(&v)) {
                    return Err("cover/inside вне текстуры".into());
                }
            }
        }
        if let Some(f) = &markup.face {
            let cheeks = [f.cheek_l, f.cheek_r].into_iter().flatten().map(|c| c.rect);
            for rect in cheeks.chain(f.pout.map(|p| p.rect)) {
                let [u, v, w, h] = rect;
                if !(w > 0. && h > 0. && u >= 8. && v >= 8. && u + w <= 16. && v + h <= 16.) {
                    return Err(format!("rect {rect:?} вне передней грани головы"));
                }
            }
        }
        if let Some(f) = &markup.finger_rects {
            for [u, v, w, h] in [f.l, f.r].into_iter().flatten().flatten() {
                if !(w > 0. && h > 0. && u >= 0. && v >= 0. && u + w <= 64. && v + h <= 64.) {
                    return Err(format!("finger_rects {:?} вне текстуры", [u, v, w, h]));
                }
            }
        }
        Ok(markup)
    }

    /// Разметка рядом со скином, если есть.
    pub fn beside(skin: &Path) -> Result<Option<Self>, String> {
        let path = skin.with_extension("skinmarkup.json");
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).map(Some).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}
