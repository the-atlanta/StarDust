//! Общие детали диалогов: кнопки `.btn`, подложка, панель `.modal`, шапка, подвал, полоса прогресса.

use std::time::Duration;

use gpui::{linear_color_stop, linear_gradient, Animation, AnimationExt, Div, Hsla, Rgba, Stateful};

use super::*;

pub(super) fn teal() -> Rgba {
    gpui::rgb(0x5cb8a8)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Ghost,
    Primary,
    Danger,
}

/// `.btn`: 11px 18px, 14px/600, радиус 11; hover светлеет, active сжимает.
pub(super) fn btn(id: &'static str, label: &'static str, kind: Kind, enabled: bool, on_click: impl Fn(&mut Window, &mut gpui::App) + 'static) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(18.))
        .py(px(11.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .text_size(px(14.))
        .line_height(px(17.))
        .font_weight(FontWeight::SEMIBOLD);
    let styled = match kind {
        Kind::Ghost => base
            .bg(theme::white_alpha(0.06))
            .border_color(theme::glass_border())
            .text_color(theme::text())
            .hover(|s| s.bg(theme::white_alpha(0.1))),
        Kind::Primary => base
            .bg(linear_gradient(
                135.,
                linear_color_stop(Hsla::from(theme::accent()), 0.),
                linear_color_stop(Hsla::from(theme::accent_2()), 1.),
            ))
            .border_color(gpui::transparent_black())
            .text_color(theme::text_on_gold())
            .hover(|s| s.shadow(theme::glow())),
        Kind::Danger => base
            .bg(gpui::rgba(0xff6b6b1f))
            .border_color(gpui::rgba(0xff6b6b4d))
            .text_color(theme::danger())
            .hover(|s| s.bg(theme::danger()).border_color(theme::danger()).text_color(gpui::white())),
    };
    let styled = styled.child(label);
    if enabled {
        styled.cursor_pointer().active(|s| s.opacity(0.85)).on_click(move |_, w, cx| on_click(w, cx))
    } else {
        styled.opacity(0.5)
    }
}

/// Подложка со скруглённой панелью по центру; плавное появление.
pub(super) fn overlay(id: &'static str, dim: Hsla, panel: AnyElement, close: Option<Box<dyn Fn(&mut Window, &mut gpui::App)>>) -> AnyElement {
    let back = div()
        .id(id)
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.))
        .bg(dim)
        .occlude()
        .when_some(close, |d, f| d.on_click(move |_, w, cx| f(w, cx)))
        .child(panel);
    back.with_animation(id, Animation::new(Duration::from_millis(if super::fixture::enabled() { 1 } else { 160 })), |d, t| d.opacity(t)).into_any_element()
}

/// `.modal`: градиент поверхности, светлая кромка, глубокая тень.
pub(super) fn panel(id: &'static str, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .w(px(width))
        .overflow_hidden()
        .rounded(px(theme::RADIUS))
        .border_1()
        .border_color(theme::white_alpha(0.1))
        .bg(linear_gradient(
            180.,
            linear_color_stop(Hsla::from(theme::surface_hover()), 0.),
            linear_color_stop(Hsla::from(theme::bg_elevated()), 1.),
        ))
        .shadow(vec![
            theme::glow_shadow(theme::black_alpha(0.65), 18., 44., -10.),
            theme::glow_shadow(theme::accent_alpha(0.35), 0., 44., -14.),
        ])
        .on_click(|_, _, cx| cx.stop_propagation())
}

pub(super) fn header(title: &str, badge: Option<String>, close: Option<impl Fn(&mut Window, &mut gpui::App) + 'static>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(20.))
        .pt(px(18.))
        .pb(px(14.))
        .border_b_1()
        .border_color(theme::glass_border())
        .bg(linear_gradient(180., linear_color_stop(theme::white_alpha(0.045), 0.), linear_color_stop(theme::white_alpha(0.), 1.)))
        .child(div().flex_1().text_size(px(18.)).line_height(px(22.)).font_weight(FontWeight::BOLD).text_color(theme::text()).child(title.to_string()))
        .children(badge.map(|text| {
            div().mr(px(8.)).px(px(10.)).py(px(4.)).rounded_full().border_1().border_color(theme::emerald_alpha(0.24)).bg(theme::emerald_alpha(0.1))
                .text_size(px(13.)).font_weight(FontWeight::EXTRA_BOLD).text_color(theme::emerald()).child(text)
        }))
        .children(close.map(|f| {
            div()
                .id("dialog-x")
                .px(px(10.))
                .py(px(6.))
                .text_size(px(16.))
                .text_color(theme::muted())
                .cursor_pointer()
                .hover(|s| s.text_color(theme::text()))
                .child("✕")
                .on_click(move |_, w, cx| f(w, cx))
        }))
}

pub(super) fn footer(buttons: Vec<Stateful<Div>>) -> Div {
    div()
        .flex()
        .justify_end()
        .gap(px(10.))
        .px(px(20.))
        .pt(px(14.))
        .pb(px(16.))
        .border_t_1()
        .border_color(theme::glass_border())
        .bg(linear_gradient(0., linear_color_stop(theme::black_alpha(0.16), 0.), linear_color_stop(theme::black_alpha(0.), 1.)))
        .children(buttons)
}

pub(super) fn bar(percent: Option<u32>) -> Div {
    let fill = div().h_full().rounded_full().shadow(vec![theme::glow_shadow(gpui::rgba(0x5cb8a866).into(), 0., 12., 0.)]).bg(linear_gradient(
        90.,
        linear_color_stop(Hsla::from(teal()), 0.),
        linear_color_stop(Hsla::from(theme::emerald()), 1.),
    ));
    let fill = match percent {
        Some(p) => fill.w(relative(p.min(100) as f32 / 100.)),
        None => fill.w(relative(0.3)).ml(relative(0.35)),
    };
    div().h(px(6.)).rounded_full().overflow_hidden().bg(theme::white_alpha(0.08)).child(fill)
}

/// Строка `.update-card__meta`: элементы через точку 3px.
pub(super) fn meta_row(items: &[String], first_accent: bool) -> Div {
    div().flex().flex_wrap().items_center().gap_x(px(14.)).gap_y(px(6.)).text_size(px(12.)).text_color(theme::muted()).children(
        items.iter().enumerate().map(|(i, t)| {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .when(i > 0, |d| d.child(div().size(px(3.)).rounded_full().bg(theme::dim())))
                .child(div().when(i == 0 && first_accent, |d| d.text_color(teal()).font_weight(FontWeight::SEMIBOLD)).child(t.clone()))
        }),
    )
}

