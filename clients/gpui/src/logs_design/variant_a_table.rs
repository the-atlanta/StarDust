use super::*;

impl LogsView {
    pub(crate) fn a_table(&self, cx: &mut Context<Self>, page: &[usize]) -> impl IntoElement {
        let header = div()
            .h(px(26.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .border_b_1()
            .border_color(white_alpha(0.08))
            .text_size(px(10.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c_muted())
            .child(div().w(px(30.)).flex_shrink_0().child("Тип"))
            .child(div().w(px(104.)).child("Время"))
            .child(div().w(px(62.)).child("Уровень"))
            .child(div().w(px(112.)).flex_shrink_0().child("Источник"))
            .child(div().flex_1().min_w(px(0.)).child("Сообщение"));

        let rows: Vec<_> = page
            .iter()
            .enumerate()
            .map(|(row_i, &idx)| {
                let e = &MOCK_ENTRIES[idx];
                let is_sel = self.selected == Some(idx);
                let zebra = row_i % 2 == 1;
                let msg_color = if is_sel { rgb(0xffffff) } else { c_text() };
                let sub_color = if is_sel { white_alpha(0.85) } else { Hsla::from(c_muted()) };
                div()
                    .id(("a-row", idx))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .h(px(21.))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .bg(if is_sel {
                        Hsla::from(c_console_blue())
                    } else if zebra {
                        white_alpha(0.035)
                    } else {
                        white_alpha(0.0)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = Some(idx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(30.))
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .w(px(8.))
                                    .h(px(8.))
                                    .rounded_full()
                                    .bg(match e.level {
                                        Level::Error => rgb(0xff453a),
                                        Level::Warn => rgb(0xffd60a),
                                        _ => c_dim(),
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .w(px(104.))
                            .flex_shrink_0()
                            .font_family("Menlo")
                            .text_size(px(11.5))
                            .text_color(sub_color)
                            .child(e.time),
                    )
                    .child(
                        div()
                            .w(px(62.))
                            .flex_shrink_0()
                            .font_family("Menlo")
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if is_sel { rgb(0xffffff) } else { e.level.color() })
                            .child(e.level.label()),
                    )
                    .child(
                        div()
                            .w(px(112.))
                            .flex_shrink_0()
                            .font_family("Menlo")
                            .text_size(px(11.))
                            .text_color(sub_color)
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(e.origin),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .font_family("Menlo")
                            .text_size(px(12.))
                            .text_color(msg_color)
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(e.message),
                    )
                    .into_any_element()
            })
            .collect();

        let body = if page.is_empty() {
            vec![div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex_col()
                        .items_center()
                        .gap(px(6.))
                        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(c_text()).child("Нет сообщений"))
                        .child(div().text_size(px(12.)).text_color(c_muted()).child("Попробуй ослабить фильтры или очистить поиск"))
                        .when(self.cleared, |d| d.child(self.reset_button(cx)))
                        .into_any_element(),
                )
                .into_any_element()]
        } else {
            rows
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .child(header)
            .child(
                div()
                    .id("a-scroll")
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .children(body),
            )
    }

    pub(crate) fn a_detail(&self) -> impl IntoElement {
        let (title, meta, msg) = match self.selected {
            Some(idx) => {
                let e = &MOCK_ENTRIES[idx];
                (
                    format!("{} ({})", e.origin, e.thread),
                    format!("Источник: {} · Уровень: {} · {}", e.source.label(), e.level.label(), e.time),
                    e.message.to_string(),
                )
            }
            None => ("—".to_string(), "Subsystem: —   Category: —".to_string(), "—".to_string()),
        };
        div()
            .h(px(104.))
            .flex_shrink_0()
            .flex_col()
            .px(px(16.))
            .py(px(10.))
            .gap(px(6.))
            .border_t_1()
            .border_color(white_alpha(0.08))
            .bg(rgb(0x0c0f1a))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(12.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(c_text()).child(SharedString::from(title)))
                    .child(div().flex_1())
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_size(px(11.))
                            .text_color(c_muted())
                            .child(SharedString::from(meta)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .rounded(px(8.))
                    .bg(c_bg_deep())
                    .border_1()
                    .border_color(white_alpha(0.06))
                    .px(px(12.))
                    .py(px(8.))
                    .overflow_hidden()
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(c_text())
                            .child(SharedString::from(msg)),
                    ),
            )
    }
}
