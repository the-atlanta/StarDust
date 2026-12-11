use super::*;

impl LogsView {
    pub(crate) fn render_console(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = self.visible_indices();
        let page = self.page(&visible);
        let shown = visible.len();
        let total = MOCK_ENTRIES.len();

        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(c_bg_deep())
            .child(self.titlebar())
            .child(self.a_toolbar(cx, window, shown))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.a_sidebar(cx))
                    .child(
                        div()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.a_table(cx, &page))
                            .child(self.a_detail()),
                    ),
            )
            .child(self.status_bar(cx, shown, total))
    }

    // ── Вариант B: Flow Lock ──────────────────────────────────────

    pub(crate) fn b_topbar(&self, cx: &mut Context<Self>, window: &mut Window) -> impl IntoElement {
        let chips = Level::ALL.iter().map(|lvl| {
            let idx = lvl.index();
            let on = self.levels[idx];
            div()
                .id(("b-level", idx))
                .flex_shrink_0()
                .flex()
                .items_center()
                .h(px(26.))
                .px(px(9.))
                .rounded(px(6.))
                .border_1()
                .border_color(if on { Hsla::from(lvl.color()).opacity(0.55) } else { white_alpha(0.1) })
                .bg(if on { Hsla::from(lvl.color()).opacity(0.14) } else { white_alpha(0.0) })
                .cursor_pointer()
                .font_family("Menlo")
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(if on { lvl.color() } else { c_dim() })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.levels[idx] = !this.levels[idx];
                    cx.notify();
                }))
                .child(lvl.label())
                .into_any_element()
        });

        let src_btn = |cx: &mut Context<Self>, id: &'static str, label: &'static str, active: bool, val: SourceFilter| {
            div()
                .id(id)
                .flex_shrink_0()
                .flex()
                .items_center()
                .h(px(26.))
                .px(px(9.))
                .rounded(px(6.))
                .cursor_pointer()
                .bg(if active { white_alpha(0.12) } else { white_alpha(0.0) })
                .font_family("Menlo")
                .text_size(px(11.))
                .font_weight(if active { FontWeight::BOLD } else { FontWeight::NORMAL })
                .text_color(if active { c_text() } else { c_muted() })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.source = val;
                    cx.notify();
                }))
                .child(label)
                .into_any_element()
        };

        div()
            .h(px(38.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .bg(rgb(0x0e0e11))
            .border_b_1()
            .border_color(white_alpha(0.09))
            .children(chips)
            .child(div().w(px(8.)).flex_shrink_0())
            .child(src_btn(cx, "b-src-all", "ALL", self.source == SourceFilter::All, SourceFilter::All))
            .child(src_btn(cx, "b-src-game", "GAME", self.source == SourceFilter::Game, SourceFilter::Game))
            .child(src_btn(cx, "b-src-launcher", "LAUNCHER", self.source == SourceFilter::Launcher, SourceFilter::Launcher))
            .child(div().flex_1())
            .child(self.search_box(cx, window, 230., true))
            .child(self.regex_chip(cx, true))
    }
}
