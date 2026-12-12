//! Шапка окна вне macOS (`TitleBar.tsx`): значок, название и свои кнопки -
//! системную полосу окно не показывает.

use gpui::{WindowControlArea, InteractiveElement};

use super::*;

fn button(area: WindowControlArea, id: &'static str, glyph: impl IntoElement) -> impl IntoElement {
    div()
        .id(id)
        .w(px(32.))
        .h(px(26.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(20.))
        .line_height(px(20.))
        .text_color(theme::text_alpha(0.8))
        .border_1()
        .border_color(gpui::transparent_black())
        .hover(move |style| match area {
            WindowControlArea::Close => style.bg(gpui::rgba(0xff6b6b2e)).border_color(gpui::rgba(0xff6b6b47)),
            _ => style.bg(theme::white_alpha(0.08)).border_color(theme::glass_border()),
        })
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
        .child(button(WindowControlArea::Min, "win-min", div().w(px(11.)).h(px(2.)).rounded_full().bg(theme::text_alpha(0.8))))
        .child(button(WindowControlArea::Close, "win-close", "×"))
}
