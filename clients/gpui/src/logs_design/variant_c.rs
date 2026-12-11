use super::*;

impl LogsView {
    pub(crate) fn render_flow(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = self.visible_indices();
        let page = self.page(&visible);
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x0a0a0c))
            .child(self.titlebar())
            .child(self.b_topbar(cx, window))
            .child(self.b_rows(cx, &page))
            .child(self.b_bottombar(cx))
    }

    // ── Вариант C: Stardust Glass ─────────────────────────────────

    pub(crate) fn c_chip_level(&self, cx: &mut Context<Self>, lvl: Level) -> impl IntoElement {
        let idx = lvl.index();
        let on = self.levels[idx];
        div()
            .id(("c-level", idx))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(28.))
            .px(px(11.))
            .rounded_full()
            .border_1()
            .border_color(if on { Hsla::from(lvl.color()).opacity(0.6) } else { Hsla::from(c_glass_border()) })
            .bg(if on { Hsla::from(lvl.color()).opacity(0.16) } else { white_alpha(0.04) })
            .cursor_pointer()
            .text_size(px(11.))
            .font_family("Menlo")
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if on { lvl.color() } else { c_dim() })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.levels[idx] = !this.levels[idx];
                cx.notify();
            }))
            .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(if on { lvl.color() } else { c_dim() }))
            .child(lvl.label())
    }

    pub(crate) fn c_segmented(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let btn = |cx: &mut Context<Self>, id: &'static str, label: &'static str, active: bool, val: SourceFilter| {
            div()
                .id(id)
                .flex()
                .items_center()
                .h(px(28.))
                .px(px(12.))
                .rounded_full()
                .cursor_pointer()
                .bg(if active { Hsla::from(c_surface_active()) } else { white_alpha(0.0) })
                .text_size(px(12.))
                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .text_color(if active { c_text() } else { c_muted() })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.source = val;
                    cx.notify();
                }))
                .child(label)
                .into_any_element()
        };
        div()
            .flex()
            .items_center()
            .h(px(32.))
            .p(px(2.))
            .rounded_full()
            .bg(white_alpha(0.05))
            .border_1()
            .border_color(c_glass_border())
            .child(btn(cx, "c-src-all", "Все", self.source == SourceFilter::All, SourceFilter::All))
            .child(btn(cx, "c-src-game", "Игра", self.source == SourceFilter::Game, SourceFilter::Game))
            .child(btn(cx, "c-src-launcher", "Лаунчер", self.source == SourceFilter::Launcher, SourceFilter::Launcher))
    }

    pub(crate) fn ghost_btn_c(&self, cx: &mut Context<Self>, id: &'static str, label: SharedString, action: GhostAction) -> impl IntoElement {
        div()
            .id(id)
            .flex_shrink_0()
            .flex()
            .items_center()
            .h(px(30.))
            .px(px(13.))
            .rounded(px(9.))
            .bg(white_alpha(0.06))
            .border_1()
            .border_color(c_glass_border())
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c_text())
            .on_click(cx.listener(move |this, _, window, cx| {
                match action {
                    GhostAction::Pause => this.paused = !this.paused,
                    GhostAction::Clear => this.cleared = true,
                    GhostAction::Copy => this.copy_visible(cx),
                    GhostAction::Show => {}
                }
                let _ = window;
                cx.notify();
            }))
            .child(label)
    }
}
