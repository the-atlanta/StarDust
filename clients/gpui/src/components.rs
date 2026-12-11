//! Переиспользуемые кусочки старого дизайна: стеклянная карточка,
//! ghost-кнопка, квадратная икон-кнопка с настоящим SVG и hero-карточка.

use gpui::{
    div, prelude::*, px, svg, App, ClickEvent, Div, FocusHandle, FontWeight, IntoElement, Window,
};

use crate::theme;

/// Базовая стеклянная карточка: `background: var(--glass)`, рамка,
/// радиус 16 и вертикальная раскладка.
pub fn glass_card() -> Div {
    div()
        .flex()
        .flex_col()
        .bg(theme::glass())
        .border_1()
        .border_color(theme::glass_border())
        .rounded(px(theme::RADIUS))
}

/// Ghost-кнопка: «Настройки», «Выйти», «Кастомизация».
pub fn ghost_button(
    id: &'static str,
    label: &'static str,
    focus: &FocusHandle,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .track_focus(focus)
        .focus(|style| style.border_color(theme::accent()))
        .flex()
        .items_center()
        .justify_center()
        .px(px(14.))
        .py(px(9.))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::white_alpha(0.06))
        .border_1()
        .border_color(theme::glass_border())
        .text_size(px(14.))
        .line_height(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::text())
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(theme::white_alpha(0.12))
                .shadow(vec![theme::glow_shadow(
                    theme::black_alpha(0.3),
                    2.,
                    8.,
                    -4.,
                )])
        })
        .active(|style| style.opacity(0.85))
        .on_click(on_click)
        .child(label)
}

/// Квадратная икон-кнопка 28×28 с SVG из ассетов старого лаунчера.
/// `currentColor` внутри SVG красится через `text_color` элемента.
pub fn icon_button(
    id: &'static str,
    icon: &'static str,
    focus: &FocusHandle,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .track_focus(focus)
        .focus(|style| style.border_color(theme::accent()))
        .flex()
        .items_center()
        .justify_center()
        .w(px(28.))
        .h(px(28.))
        .rounded(px(8.))
        .bg(theme::white_alpha(0.05))
        .border_1()
        .border_color(theme::white_alpha(0.1))
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(theme::white_alpha(0.12))
                .border_color(theme::icon_hover_border())
        })
        .active(|style| style.opacity(0.85))
        .on_click(on_click)
        .child(
            svg()
                .path(icon)
                .w(px(16.))
                .h(px(16.))
                .text_color(theme::white_alpha(1.)),
        )
}
