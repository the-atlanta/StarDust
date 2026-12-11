use super::*;

impl LogsView {
    pub(crate) fn render_glass(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = self.visible_indices();
        let page = self.page(&visible);
        let shown = visible.len();
        let total = MOCK_ENTRIES.len();
        let paused = self.paused;

        let rows: Vec<gpui::AnyElement> = page
            .iter()
            .map(|&idx| {
                let e = &MOCK_ENTRIES[idx];
                let is_sel = self.selected == Some(idx);
                div()
                    .id(("c-row", idx))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .h(px(24.))
                    .flex_shrink_0()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(if is_sel { accent_alpha(0.13) } else { white_alpha(0.0) })
                    .border_1()
                    .border_color(if is_sel { accent_alpha(0.35) } else { white_alpha(0.0) })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = Some(idx);
                        cx.notify();
                    }))
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().flex_shrink_0().bg(e.level.color()))
                    .child(
                        div()
                            .w(px(88.))
                            .flex_shrink_0()
                            .font_family("Menlo")
                            .text_size(px(11.))
                            .text_color(c_muted())
                            .child(e.time),
                    )
                    .child(
                        div()
                            .w(px(52.))
                            .flex_shrink_0()
                            .font_family("Menlo")
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(e.level.color())
                            .child(e.level.label()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(5.))
                            .bg(white_alpha(0.07))
                            .border_1()
                            .border_color(c_glass_border())
                            .font_family("Menlo")
                            .text_size(px(9.))
                            .text_color(c_muted())
                            .child(e.source.label()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(12.5))
                            .text_color(if e.level == Level::Error { rgb(0xffa3ad) } else { c_text() })
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(e.message),
                    )
                    .into_any_element()
            })
            .collect();

        let detail_text = match self.selected {
            Some(idx) => {
                let e = &MOCK_ENTRIES[idx];
                format!("{} · {} — {}", e.origin, e.thread, e.message)
            }
            None => "Выбери строку, чтобы увидеть детали".to_string(),
        };

        let body = if page.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex_col()
                        .items_center()
                        .gap(px(6.))
                        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(c_text()).child("Нет строк"))
                        .child(div().text_size(px(12.)).text_color(c_muted()).child("Фильтры ничего не пропустили — сбрось их"))
                        .when(self.cleared || shown == 0, |d| d.child(self.reset_button(cx)))
                        .into_any_element(),
                )
                .into_any_element()
        } else {
            div()
                .id("c-scroll")
                .flex_col()
                .gap(px(1.))
                .px(px(6.))
                .py(px(6.))
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };

        div()
            .relative()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(c_bg_deep())
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .w_full()
                    .h(px(150.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(c_aurora_top(), 0.),
                        linear_color_stop(rgba(0x06081000), 1.),
                    )),
            )
            .child(self.titlebar())
            .child(
                div()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .px(px(18.))
                    .pb(px(18.))
                    .gap(px(12.))
                    // Шапка экрана
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex_col()
                                    .gap(px(1.))
                                    .child(div().text_size(px(20.)).line_height(px(24.)).font_weight(FontWeight::EXTRA_BOLD).text_color(c_text()).child("Логи"))
                                    .child(div().text_size(px(12.)).text_color(c_muted()).child(if paused { "поток на паузе" } else { "latest.log · поток живой" })),
                            )
                            .child(div().flex_1())
                            .child(self.follow_toggle(cx, false))
                            .child(self.ghost_btn_c(cx, "c-pause", SharedString::from(if paused { "Продолжить" } else { "Пауза" }), GhostAction::Pause))
                            .child(self.ghost_btn_c(cx, "c-clear", "Очистить".into(), GhostAction::Clear)),
                    )
                    // Карточка лога
                    .child(
                        div()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .rounded(px(16.))
                            .bg(c_glass())
                            .border_1()
                            .border_color(c_glass_border())
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .px(px(14.))
                                    .py(px(10.))
                                    .border_b_1()
                                    .border_color(c_glass_border())
                                    .children(Level::ALL.iter().map(|lvl| self.c_chip_level(cx, *lvl).into_any_element()).collect::<Vec<_>>())
                                    .child(div().w(px(4.)).flex_shrink_0())
                                    .child(self.c_segmented(cx))
                                    .child(div().flex_1())
                                    .child(self.search_box(cx, window, 230., false))
                                    .child(self.regex_chip(cx, false)),
                            )
                            .child(body)
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .mx(px(14.))
                                    .h(px(36.))
                                    .px(px(10.))
                                    .mb(px(8.))
                                    .rounded(px(9.))
                                    .bg(white_alpha(0.04))
                                    .border_1()
                                    .border_color(c_glass_border())
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .font_family("Menlo")
                                            .text_size(px(11.))
                                            .text_color(c_muted())
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .child(SharedString::from(detail_text)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .px(px(14.))
                                    .h(px(44.))
                                    .border_t_1()
                                    .border_color(c_glass_border())
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .font_family("Menlo")
                                            .text_size(px(11.5))
                                            .text_color(c_muted())
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .child(log_path(self.source)),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(11.))
                                            .text_color(c_dim())
                                            .child(SharedString::from(format!("показано {} из {}", shown, total))),
                                    )
                                    .child(self.ghost_btn_c(cx, "c-copy", SharedString::from(if self.copied { "Скопировано" } else { "Copy" }), GhostAction::Copy))
                                    .child(self.ghost_btn_c(cx, "c-show", SharedString::from(show_in_label()), GhostAction::Show)),
                            ),
                    ),
            )
    }
}
