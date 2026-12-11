//! Выбор своего акцента: кружок текущего цвета, hex-поле (Enter) и палитра.
//! Нативного `<input type=color>` в GPUI нет, поэтому палитра внутри окна.

use super::*;

const PALETTE: [u32; 12] = [
    0x7c5cff, 0x5b8cff, 0x3dc9ff, 0x2dd4a7, 0x6ee06e, 0xe6d84a, 0xffa94d, 0xff6b6b, 0xff5fa8, 0xd35bff, 0xb0b7c3, 0xffffff,
];

impl HomeView {
    pub(crate) fn set_custom_accent(&mut self, hex: u32, cx: &mut Context<Self>) {
        theme::set_custom(hex);
        let text = format!("#{:06x}", hex);
        self.custom_input.update(cx, |input, cx| input.set_text(&text, cx));
        self.apply_appearance(cx);
    }

    pub(crate) fn accent_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = theme::custom_hex();
        let swatch = |hex: u32, size: f32| div().size(px(size)).flex_shrink_0().rounded_full().bg(gpui::rgb(hex));
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(swatch(current, 28.).border_1().border_color(theme::glass_border_strong()))
            .child(div().w(px(110.)).child(self.custom_input.clone()))
            .child(div().flex().flex_wrap().gap(px(6.)).children(PALETTE.iter().map(|&hex| {
                swatch(hex, 22.)
                    .id(("accent-swatch", hex as usize))
                    .cursor_pointer()
                    .border_2()
                    .border_color(if hex == current { gpui::rgb(0xffffff) } else { gpui::rgb(hex) })
                    .hover(|s| s.opacity(0.8))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_custom_accent(hex, cx)))
            })))
            .into_any_element()
    }
}
