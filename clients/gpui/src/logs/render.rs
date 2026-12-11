use super::*;

pub(crate) enum ToolbarAction {
    Pause,
    Clear,
    Follow,
    Copy,
    Show,
}

impl Render for LogsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = self.visible_indices();
        let count = visible.len();
        let path = self.log_path.clone();
        let tail = format!("tail -f {path}");

        // Follow: доезжаем до хвоста только когда список изменился, иначе
        // каждый кадр отменял бы прокрутку колесом.
        let key = (count, self.received);
        if self.follow && count > 0 && self.stuck_at != Some(key) {
            self.stuck_at = Some(key);
            self.scroll.scroll_to_item(count - 1, ScrollStrategy::Bottom);
        }

        let rows = cx.processor(move |this: &mut Self, range: std::ops::Range<usize>, _window, _cx| {
            let visible = this.visible_indices();
            range
                .filter_map(|index| visible.get(index).copied())
                .map(|entry_index| this.row(&this.entries[entry_index]).into_any_element())
                .collect::<Vec<_>>()
        });

        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h(px(0.))
            .rounded(px(theme::RADIUS))
            .overflow_hidden()
            .bg(rgb(0x0a0a0c))
            .border_1()
            .border_color(theme::glass_border())
            // ── Верхняя панель ─────────────────────────────────
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(9.))
                    .border_b_1()
                    .border_color(theme::white_alpha(0.08))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .child(self.chip_level(0, cx))
                            .child(self.chip_level(1, cx))
                            .child(self.chip_level(2, cx))
                            .child(self.chip_level(3, cx)),
                    )
                    .child(div().w(px(1.)).h(px(18.)).bg(theme::white_alpha(0.1)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .h(px(28.))
                            .p(px(2.))
                            .rounded_full()
                            .bg(theme::white_alpha(0.05))
                            .border_1()
                            .border_color(theme::glass_border())
                            .child(self.source_button("src-all", SourceFilter::All, cx))
                            .child(self.source_button("src-game", SourceFilter::Game, cx))
                            .child(self.source_button("src-launcher", SourceFilter::Launcher, cx)),
                    )
                    .child(div().flex_1())
                    .child(div().w(px(220.)).child(self.search_box(window, cx)))
                    .child(self.regex_toggle(cx)),
            )
            // ── Inline-ошибка regex ───────────────────────────
            .when_some(self.regex_error.clone(), |this, error| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(12.))
                        .py(px(5.))
                        .bg(Hsla::from(theme::danger()).opacity(0.12))
                        .border_b_1()
                        .border_color(Hsla::from(theme::danger()).opacity(0.35))
                        .text_size(px(11.))
                        .font_family(mono_font())
                        .text_color(theme::danger())
                        .child("Regex error:")
                        .child(error),
                )
            })
            // ── Строки (виртуализированы) ─────────────────────
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .on_scroll_wheel(cx.listener(Self::on_wheel))
                    .child(
                        uniform_list("log-rows", count, rows)
                            .track_scroll(self.scroll.clone())
                            .h_full(),
                    ),
            )
            // ── Нижний тулбар ────────────────────────────────
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(theme::white_alpha(0.08))
                    .child(self.toolbar_button("tb-stop", if self.paused { "Resume".into() } else { "Stop".into() }, self.paused, ToolbarAction::Pause, cx))
                    .child(self.toolbar_button("tb-clear", "Clear".into(), false, ToolbarAction::Clear, cx))
                    .child(self.toolbar_button("tb-follow", "Follow".into(), self.follow, ToolbarAction::Follow, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .text_ellipsis()
                            .font_family(mono_font())
                            .text_size(px(10.5))
                            .text_color(theme::muted())
                            .child(tail),
                    )
                    .child(self.toolbar_button("tb-copy", "Copy".into(), false, ToolbarAction::Copy, cx))
                    .child(self.toolbar_button("tb-show", show_in_label().into(), false, ToolbarAction::Show, cx)),
            )
    }
}

// ── Текстовый элемент поля поиска (курсор/выделение) ─────────────
