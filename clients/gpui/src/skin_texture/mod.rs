//! Текстура скина по умолчанию (64×64), запечённая из `assets/skins/default.png`.
//!
//! Источник: встроенный `DEFAULT_SKIN` из `old_source/launcher/src/components/SkinViewer3D.tsx`.
//! Формат пикселя - `0xRRGGBBAA`. Файл сгенерирован, руками не править.


pub const WIDTH: usize = 64;
pub const HEIGHT: usize = 64;

pub const PIXELS: [u32; 4096] = {
    let mut out = [0u32; 4096];
    let mut i = 0;
    while i < 1024 {
        out[i] = pixels_0::CHUNK[i];
        out[1024 + i] = pixels_1::CHUNK[i];
        out[2048 + i] = pixels_2::CHUNK[i];
        out[3072 + i] = pixels_3::CHUNK[i];
        i += 1;
    }
    out
};

/// RGBA-компоненты пикселя текстуры.
///
/// Сначала — runtime-текстура из `STARDUST_GPUI_SKIN` (если задана и
/// загрузилась), иначе встроенная текстура по умолчанию.
pub fn texel(x: usize, y: usize) -> (u8, u8, u8, u8) {
    if let Some(skin) = runtime_skin() {
        return skin.pixels.get(y * WIDTH + x).copied().unwrap_or((0, 0, 0, 0));
    }
    let v = PIXELS[y * WIDTH + x];
    (
        ((v >> 24) & 0xff) as u8,
        ((v >> 16) & 0xff) as u8,
        ((v >> 8) & 0xff) as u8,
        (v & 0xff) as u8,
    )
}

pub struct RuntimeSkin {
    pub pixels: Vec<(u8, u8, u8, u8)>,
    /// Slim по сырым пикселям, посчитан ДО нормализации (см. detect_slim_raw).
    pub slim_detected: bool,
}

static RUNTIME_SKIN: std::sync::OnceLock<Option<RuntimeSkin>> = std::sync::OnceLock::new();

pub fn runtime_skin() -> Option<&'static RuntimeSkin> {
    RUNTIME_SKIN.get_or_init(load_runtime_skin).as_ref()
}

fn load_runtime_skin() -> Option<RuntimeSkin> {
    let path = crate::env_gate::var_os("STARDUST_GPUI_SKIN")?;
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut pixels: Vec<(u8, u8, u8, u8)> = img
        .pixels()
        .map(|p| (p[0], p[1], p[2], p[3]))
        .collect();
    // Slim-детект строго по сырым пикселям: после make_inner_parts_opaque
    // колонка-признак (x=46, левый рукав) становится непрозрачной.
    let slim_detected = detect_slim_raw(&pixels, w, h);
    if (w, h) == (64, 64) {
        make_inner_parts_opaque(&mut pixels);
        Some(RuntimeSkin {
            pixels,
            slim_detected,
        })
    } else if (w, h) == (64, 32) {
        Some(RuntimeSkin {
            pixels: normalize_legacy(pixels),
            slim_detected,
        })
    } else {
        None
    }
}

pub(crate) mod pixels_0;
pub(crate) mod pixels_1;
pub(crate) mod pixels_2;
pub(crate) mod pixels_3;
pub(crate) mod runtime;
#[cfg(test)]
mod tests;
pub(crate) use runtime::*;
