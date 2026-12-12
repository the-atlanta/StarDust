//! Общий каркас вложенных экранов: шапка "← Назад" и боковая навигация 180px.

use super::*;
use super::ui;

impl HomeView {
    pub(crate) fn page_header(
        &self,
        title: &'static str,
        right: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(15.))
            .px(px(22.))
            .py(px(16.))
            .bg(theme::header_bg())
            .border_b_1()
            .border_color(theme::glass_border())
            .child(ui::button("page-back", "← Назад", false).h(px(36.)).px(px(15.5)).on_click(
                cx.listener(|this, _, _, cx| this.open(Screen::Main, cx)),
            ))
            .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).text_color(theme::text()).child(title))
            .child(div().flex_1())
            .children(right.map(|text| ui::caption(text).font_weight(FontWeight::BOLD)))
    }

    pub(crate) fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = screen;
        self.settings_scroll = gpui::ScrollHandle::new();
        self.logs_open = false;
        cx.notify();
    }

    pub(crate) fn side_nav(
        &self,
        labels: &[&'static str],
        active: usize,
        pick: impl Fn(&mut Self, usize, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let items: Vec<AnyElement> = labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let pick = pick.clone();
                div()
                    .id(("side-nav", i))
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(36.))
                    .px(px(14.))
                    .pb(px(2.))
                    .rounded(px(theme::RADIUS_SM))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if i == active { theme::text() } else { theme::muted() })
                    .when(i == active, |d| {
                        d.bg(theme::accent_alpha(0.16)).child(
                            div().absolute().left(px(4.)).top(px(9.)).bottom(px(9.)).w(px(3.)).rounded_full().bg(ui::accent_fill()),
                        )
                    })
                    .hover(|s| s.bg(theme::white_alpha(0.04)))
                    .on_click(cx.listener(move |this, _, _, cx| pick(this, i, cx)))
                    .child(*label)
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(4.))
            .w(px(180.))
            .px(px(12.))
            .py(px(22.))
            .border_r_1()
            .border_color(theme::glass_border())
            .children(items)
    }

    /// Прокручиваемое тело страницы с колонкой до 796px по центру.
    pub(crate) fn page_body(&self, children: Vec<AnyElement>) -> impl IntoElement {
        if crate::env_gate::var("STARDUST_GPUI_SCROLL").as_deref() == Some("bottom") {
            self.settings_scroll.scroll_to_bottom();
        }
        div()
            .id("page-body")
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .flex()
            .flex_col()
            .items_center()
            .pl(px(62.))
            .pr(px(if self.settings_scroll.max_offset().height > px(0.) { 70. } else { 62. }))
            .py(px(28.))
            .child(div().flex().flex_col().flex_shrink_0().w_full().max_w(px(1076.)).gap(px(26.)).children(children))
    }
}
