use super::*;

impl LogsView {
    pub(crate) fn a_toolbar(&self, cx: &mut Context<Self>, window: &mut Window, visible_count: usize) -> impl IntoElement {
        let paused = self.paused;
        div()
            .h(px(52.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .border_b_1()
            .border_color(white_alpha(0.08))
            .child(
                div()
                    .flex_col()
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c_text())
                            .child("Логи"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c_muted())
                            .child(SharedString::from(format!("{} сообщений", visible_count))),
                    ),
            )
            .child(div().flex_1())
            .child(self.follow_toggle(cx, false))
            .child(
                div()
                    .id("a-pause")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(px(9.))
                    .bg(white_alpha(0.06))
                    .border_1()
                    .border_color(white_alpha(0.12))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c_text())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.paused = !this.paused;
                        cx.notify();
                    }))
                    .child(if paused { "▶ Продолжить" } else { "❚❚ Пауза" }),
            )
            .child(
                div()
                    .id("a-clear")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(px(9.))
                    .bg(white_alpha(0.06))
                    .border_1()
                    .border_color(white_alpha(0.12))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(c_muted())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cleared = true;
                        cx.notify();
                    }))
                    .child("Очистить"),
            )
            .child(self.search_box(cx, window, 250., false))
            .child(self.regex_chip(cx, false))
    }

    pub(crate) fn a_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (game, launcher, total, lv) = self.counts();
        let src_row = |this: &LogsView, cx: &mut Context<Self>, id: &'static str, label: &'static str, count: usize, active: bool| {
            let _ = this;
            div()
                .id(id)
                .flex()
                .items_center()
                .w_full()
                .h(px(28.))
                .px(px(10.))
                .rounded(px(7.))
                .cursor_pointer()
                .bg(if active { Hsla::from(c_console_blue()) } else { white_alpha(0.0) })
                .text_size(px(13.))
                .text_color(if active { rgb(0xffffff) } else { c_text() })
                .child(div().flex_1().overflow_hidden().text_ellipsis().child(label))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(if active { white_alpha(0.85) } else { Hsla::from(c_muted()) })
                        .child(SharedString::from(count.to_string())),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.source = match id {
                        "src-all" => SourceFilter::All,
                        "src-game" => SourceFilter::Game,
                        _ => SourceFilter::Launcher,
                    };
                    cx.notify();
                }))
        };
        let section = |title: &'static str| {
            div()
                .px(px(10.))
                .pt(px(10.))
                .pb(px(4.))
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c_dim())
                .child(title.to_uppercase())
        };

        let errors_active = self.levels == [false, false, true, true];
        let all_active = self.levels.iter().all(|v| *v);

        div()
            .w(px(216.))
            .flex_shrink_0()
            .flex_col()
            .px(px(10.))
            .pb(px(12.))
            .bg(rgb(0x10131f))
            .border_r_1()
            .border_color(white_alpha(0.07))
            .child(section("Источники"))
            .child(src_row(self, cx, "src-all", "Все сообщения", total, self.source == SourceFilter::All))
            .child(src_row(self, cx, "src-game", "Игра · latest.log", game, self.source == SourceFilter::Game))
            .child(src_row(self, cx, "src-launcher", "Лаунчер", launcher, self.source == SourceFilter::Launcher))
            .child(section("Фильтры"))
            .child(
                div()
                    .id("preset-all")
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .bg(if all_active { white_alpha(0.14) } else { white_alpha(0.0) })
                    .text_size(px(13.))
                    .font_weight(if all_active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(c_text())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.levels = [true, true, true, true];
                        cx.notify();
                    }))
                    .child("Все сообщения"),
            )
            .child(
                div()
                    .id("preset-errors")
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .bg(if errors_active { white_alpha(0.14) } else { white_alpha(0.0) })
                    .text_size(px(13.))
                    .font_weight(if errors_active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(c_text())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.levels = [false, false, true, true];
                        cx.notify();
                    }))
                    .child("Ошибки и сбои"),
            )
            .child(section("Уровни"))
            .children(Level::ALL.iter().map(|lvl| {
                let idx = lvl.index();
                let on = self.levels[idx];
                div()
                    .id(("level-a", idx))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .w_full()
                    .h(px(26.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(white_alpha(0.05)))
                    .child(
                        div()
                            .w(px(8.))
                            .h(px(8.))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(if on { lvl.color() } else { c_dim() }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .font_family("Menlo")
                            .text_color(if on { c_text() } else { c_dim() })
                            .child(lvl.label()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c_muted())
                            .child(SharedString::from(lv[idx].to_string())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.levels[idx] = !this.levels[idx];
                        cx.notify();
                    }))
                    .into_any_element()
            }))
    }
}
