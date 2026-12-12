//! Виджеты оригинала (.btn, .segmented, .toggle, панели) для экранов 1:1.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, App, ClickEvent, Div, FontWeight,
    SharedString, Stateful, Window,
};

use crate::theme;

pub(crate) fn accent_fill() -> gpui::Background {
    linear_gradient(135., linear_color_stop(theme::accent(), 0.), linear_color_stop(theme::accent_2(), 1.))
}

/// `.btn` / `.btn--primary`.
pub(crate) fn button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(18.))
        .h(px(40.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .active(|s| s.opacity(0.85))
        .child(label.into());
    if primary {
        base.border_color(gpui::transparent_black())
            .bg(accent_fill())
            .text_color(theme::text_on_gold())
            .hover(|s| s.shadow(theme::glow()))
    } else {
        base.border_color(theme::glass_border())
            .bg(theme::white_alpha(0.06))
            .text_color(theme::text())
            .hover(|s| s.bg(theme::white_alpha(0.1)))
    }
}

/// Панель-карточка секции настроек.
/// `.btn--danger`: под курсором заливается красным, текст белый.
pub(crate) fn danger_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(18.))
        .h(px(40.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(gpui::rgba(0xff7a8a66))
        .bg(gpui::rgba(0xff7a8a1f))
        .text_color(theme::danger())
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.bg(theme::danger()).border_color(theme::danger()).text_color(gpui::white()))
        .active(|s| s.opacity(0.85))
        .child(label.into())
}

pub(crate) fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .p(px(18.))
        .gap(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme::glass_border())
        .bg(gpui::rgba(0x181c304d))
}

pub(crate) fn heading(text: impl Into<SharedString>) -> Div {
    div().text_size(px(14.)).font_weight(FontWeight::BOLD).text_color(theme::text()).child(text.into())
}

pub(crate) fn caption(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).line_height(px(18.)).text_color(theme::muted()).child(text.into())
}

/// `.segmented`: равные варианты, активный залит акцентом.
pub(crate) fn segmented(
    id: &'static str,
    options: &[&'static str],
    active: usize,
    on_pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .gap(px(4.))
        .p(px(3.))
        .h(px(41.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(theme::glass_border())
        .bg(theme::black_alpha(0.2))
        .children(options.iter().enumerate().map(|(i, label)| {
            let pick = on_pick.clone();
            div()
                .id((id, i))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .when(i == active, |d| d.bg(accent_fill()).text_color(theme::text_on_gold()))
                .when(i != active, |d| d.text_color(theme::muted()))
                .on_click(move |_: &ClickEvent, window, cx| pick(i, window, cx))
                .child(*label)
        }))
}

fn knob(on: bool) -> Div {
    div()
        .w(px(48.))
        .h(px(28.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .rounded_full()
        .when(on, |d| d.bg(accent_fill()))
        .when(!on, |d| d.bg(theme::white_alpha(0.1)))
        .child(
            div()
                .w(px(22.))
                .h(px(22.))
                .ml(px(if on { 23. } else { 3. }))
                .rounded_full()
                .bg(if on { gpui::rgb(0x2a2a3c) } else { gpui::rgb(0xffffff) }),
        )
}

/// `.toggle-row`: заголовок с пояснением и переключатель справа.
pub(crate) fn toggle_row(
    id: &'static str,
    title: &'static str,
    note: &'static str,
    on: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(12.))
        .cursor_pointer()
        .on_click(on_click)
        .child(div().flex_1().flex().flex_col().gap(px(2.)).child(heading(title)).child(caption(note)))
        .child(knob(on))
}

/// Поле ввода (пока без набора текста): значение или плейсхолдер.
pub(crate) fn field(value: impl Into<SharedString>, placeholder: bool) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .h(px(42.))
        .px(px(14.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(theme::glass_border())
        .bg(theme::black_alpha(0.25))
        .text_size(px(14.))
        .text_color(if placeholder { theme::dim() } else { theme::text() })
        .child(value.into())
}

/// Строка "ключ - значение" в таблице сведений.
pub(crate) fn info_row(label: &'static str, value: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(23.))
        .text_size(px(13.))
        .child(div().text_color(theme::muted()).child(label))
        .child(div().text_color(theme::text()).child(value.into()))
}
