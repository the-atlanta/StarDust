//! Шапка окна вне macOS (`TitleBar.tsx`): значок, название и свои кнопки -
//! системную полосу окно не показывает.

use gpui::{WindowControlArea, InteractiveElement};

use super::*;

fn button(area: WindowControlArea, id: &'static str, glyph: &'static str) -> impl IntoElement {
    div()
        .id(id)
        .w(px(32.))
        .h(px(26.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(16.))
        .text_color(theme::text_alpha(0.8))
        .border_1()
        .border_color(gpui::transparent_black())
        .hover(|style| style.bg(theme::white_alpha(0.08)).border_color(theme::glass_border()).text_color(gpui::white()))
        // Нажатие обрабатывает сама Windows по области окна.
        .window_control_area(area)
        .child(glyph)
}

pub(super) fn titlebar() -> impl IntoElement {
    div()
        .h(px(38.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .pl(px(14.))
        .pr(px(8.))
        .gap(px(6.))
        .bg(theme::titlebar_bg())
        .border_b_1()
        .border_color(theme::glass_border())
        .child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .gap(px(9.))
                .window_control_area(WindowControlArea::Drag)
                .child(gpui::img("icons/logo.svg").w(px(18.)).h(px(18.)))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::text_alpha(0.82))
                        .child("StarDust Launcher"),
                ),
        )
        .child(button(WindowControlArea::Min, "win-min", "–"))
        .child(button(WindowControlArea::Close, "win-close", "×"))
}
