//! Холст меню значка: рисование в DIB с альфой.

use super::flyout_sys::*;

/// Холст меню: ARGB с домноженной альфой, чтобы сквозь него был виден акрил.
/// GDI альфу не пишет, поэтому текст берётся из него только как покрытие.
pub(super) struct Canvas {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) dc: [Handle; 2],
    bitmap: [Handle; 2],
    bits: [*mut u32; 2],
}

/// Наложить цвет ARGB с покрытием 0..=255 поверх домноженного пикселя.
pub(super) fn over(under: u32, color: u32, coverage: u32) -> u32 {
    let alpha = (color >> 24) * coverage / 255;
    let mix = |shift: u32, top: u32| ((top * alpha + ((under >> shift) & 255) * (255 - alpha)) / 255) << shift;
    mix(24, 255) | mix(16, (color >> 16) & 255) | mix(8, (color >> 8) & 255) | mix(0, color & 255)
}

impl Canvas {
    pub(super) fn new(width: i32, height: i32) -> Option<Self> {
        let info = BitmapInfo { size: 40, width, height: -height, planes: 1, bits: 32, rest: [0; 6] };
        let mut canvas = Self { width, height, dc: [std::ptr::null_mut(); 2], bitmap: [std::ptr::null_mut(); 2], bits: [std::ptr::null_mut(); 2] };
        for i in 0..2 {
            // SAFETY: описание живёт до конца вызова; объекты освобождает Drop.
            unsafe {
                canvas.dc[i] = CreateCompatibleDC(std::ptr::null_mut());
                canvas.bitmap[i] = CreateDIBSection(canvas.dc[i], &info, 0, &mut canvas.bits[i], std::ptr::null_mut(), 0);
                if canvas.bitmap[i].is_null() {
                    return None;
                }
                SelectObject(canvas.dc[i], canvas.bitmap[i]);
            }
        }
        Some(canvas)
    }

    fn pixels(&mut self, layer: usize) -> &mut [u32] {
        // SAFETY: DIB ровно width*height пикселей и живёт вместе с холстом.
        unsafe { std::slice::from_raw_parts_mut(self.bits[layer], (self.width * self.height) as usize) }
    }

    pub(super) fn clear(&mut self, argb: u32) {
        self.pixels(0).fill(argb);
    }

    pub(super) fn round(&mut self, [l, t, r, b]: [i32; 4], radius: i32, color: u32) {
        let (width, height) = (self.width, self.height);
        let pixels = self.pixels(0);
        for y in t.max(0)..b.min(height) {
            for x in l.max(0)..r.min(width) {
                // Расстояние за пределы внутреннего прямоугольника даёт сглаженный угол.
                let out = |p: f32, low: i32, high: i32| ((low + radius) as f32 - p).max(p - (high - radius) as f32).max(0.0);
                let far = out(x as f32 + 0.5, l, r).hypot(out(y as f32 + 0.5, t, b));
                let coverage = ((radius as f32 - far + 0.5).clamp(0.0, 1.0) * 255.0) as u32;
                let at = (y * width + x) as usize;
                pixels[at] = over(pixels[at], color, if radius == 0 { 255 } else { coverage });
            }
        }
    }

    /// Строка слева, по центру прямоугольника по высоте.
    pub(super) fn text(&mut self, text: &str, mut rect: [i32; 4], size: i32, face: &str, color: u32) {
        let text = wide(text);
        self.pixels(1).fill(0);
        // SAFETY: шрифт выбирается в dc и возвращается до удаления; 4 — серое сглаживание.
        unsafe {
            let font = CreateFontW(-size, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 4, 0, wide(face).as_ptr());
            let old = SelectObject(self.dc[1], font);
            SetBkMode(self.dc[1], 1);
            SetTextColor(self.dc[1], 0x00FF_FFFF);
            // SINGLELINE | VCENTER | NOPREFIX.
            DrawTextW(self.dc[1], text.as_ptr(), -1, &mut rect, 0x824);
            GdiFlush();
            SelectObject(self.dc[1], old);
            DeleteObject(font);
        }
        for i in 0..(self.width * self.height) as usize {
            let coverage = self.pixels(1)[i] & 255;
            if coverage > 0 {
                self.pixels(0)[i] = over(self.pixels(0)[i], color, coverage);
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        for i in 0..2 {
            // SAFETY: сначала dc (он держит растр выбранным), затем растр.
            unsafe {
                DeleteDC(self.dc[i]);
                DeleteObject(self.bitmap[i]);
            }
        }
    }
}
