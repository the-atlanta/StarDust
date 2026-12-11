use super::*;

/// Текстурированная грань: по текселям, как в BoxGeometry + шейдере.
pub(crate) fn paint_textured_face(
    bitmap: &mut Bitmap,
    camera: &Camera,
    quad: &FaceQuad,
    texture: &SkinTexture,
    cape: Option<&CapeTexture>,
    translucent: bool,
) {
    let uv = quad.uv;
    let w = (uv.u2 - uv.u1).abs().round() as usize;
    let h = (uv.v2 - uv.v1).abs().round() as usize;
    if w == 0 || h == 0 {
        return;
    }
    let u0 = uv.u1.min(uv.u2) as usize;
    let v0 = uv.v1.min(uv.v2) as usize;

    // Плащ сэмплится из cape-текстуры, остальные грани - из скина.
    let texel_color = |x: usize, y: usize| -> Option<[u8; 4]> {
        if quad.cape {
            cape.and_then(|cape| cape_color(cape, x, y, quad.shade))
        } else {
            paint_color(texture, cape, x, y, quad.shade, quad.outer)
        }
    };
    for row in 0..h {
        let mut col = 0;
        while col < w {
            let color = texel_color(u0 + col, v0 + row);
            let mut end = col + 1;
            while end < w && texel_color(u0 + end, v0 + row) == color {
                end += 1;
            }
            if let Some(color) = color.filter(|c| (c[3] < 255) == translucent) {
                let s0 = col as f32 / w as f32;
                let s1 = end as f32 / w as f32;
                // corner0 соответствует (u1, v2) - t=0 внизу текстуры.
                let t0 = 1. - (row + 1) as f32 / h as f32;
                let t1 = 1. - row as f32 / h as f32;
                let point = |s: f32, t: f32| {
                    [
                        quad.origin[0] + quad.du[0] * s + quad.dv[0] * t,
                        quad.origin[1] + quad.du[1] * s + quad.dv[1] * t,
                        quad.origin[2] + quad.du[2] * s + quad.dv[2] * t,
                    ]
                };
                let corners = [
                    point(s0, t0),
                    point(s1, t0),
                    point(s1, t1),
                    point(s0, t1),
                ];
                let screen = corners.map(|corner| camera.project(corner));
                let depths = corners.map(|corner| camera.depth(corner));
                bitmap.fill_quad_z(screen, depths, color);
            }
            col = end;
        }
    }
}

/// Цвет текселя по правилам шейдера npm-dist @daidr (его использует
/// оригинал; vendor-снимок в этом репозитории отстаёт на одну правку):
/// внешний слой - alpha test 0.01 и исходная alpha сохраняется
/// ("Keep original alpha for semi-transparent outer layer pixels"),
/// внутренний - полностью непрозрачный (`SkinViewer.ts:515,525`).
pub(crate) fn paint_color(
    texture: &SkinTexture,
    _cape: Option<&CapeTexture>,
    x: usize,
    y: usize,
    shade: f32,
    outer: bool,
) -> Option<[u8; 4]> {
    texel_color(texture.texel(x, y), shade, outer)
}

/// Тот же шейдер-цвет, но тексель берётся из текстуры плаща (64×32):
/// плащ - внешний слой (alpha сохраняется, alpha-test 0.01).
pub(crate) fn cape_color(
    cape: &CapeTexture,
    x: usize,
    y: usize,
    shade: f32,
) -> Option<[u8; 4]> {
    texel_color(cape.texel(x, y), shade, true)
}

fn texel_color(texel: [u8; 4], shade: f32, outer: bool) -> Option<[u8; 4]> {
    let [r, g, b, a] = texel;
    let channel = |c: u8| (c as f32 / 255. * shade).clamp(0., 1.) * 255.;
    // Полностью прозрачные тексели пропускаем в обоих слоях: иначе RGB
    // под alpha=0 (обычно чёрный) закрашивал бы модель чёрным.
    // Полупрозрачные outer-тексели (линзы очков: (0,0,0,113)) не форсим
    // в непрозрачные: `blend` источника-над-фоном покажет под ними
    // внутренний слой, как в оригинале.
    if a == 0 {
        return None;
    }
    if outer && a as f32 / 255. < 0.01 {
        return None;
    }
    let alpha = if outer { a } else { 255 };
    Some([channel(r) as u8, channel(g) as u8, channel(b) as u8, alpha])
}
