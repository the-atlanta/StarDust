use super::*;

impl LogsView {
    pub(crate) fn reset_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("logs-reset")
            .flex()
            .items_center()
            .h(px(30.))
            .mt(px(2.))
            .px(px(14.))
            .rounded(px(8.))
            .bg(white_alpha(0.08))
            .border_1()
            .border_color(white_alpha(0.14))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c_text())
            .on_click(cx.listener(|this, _, _, cx| {
                this.cleared = false;
                this.query.clear();
                this.levels = [true, true, true, true];
                cx.notify();
            }))
            .child("Сбросить фильтры")
    }

    pub(crate) fn status_bar(&self, cx: &mut Context<Self>, total_shown: usize, total_all: usize) -> impl IntoElement {
        let copied = self.copied;
        div()
            .h(px(36.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .border_t_1()
            .border_color(white_alpha(0.08))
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
                    .child(SharedString::from(format!("показано {} из {}", total_shown, total_all))),
            )
            .child(
                div()
                    .id("logs-copy")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(26.))
                    .px(px(12.))
                    .rounded(px(7.))
                    .bg(if copied { accent_alpha(0.2) } else { white_alpha(0.06) })
                    .border_1()
                    .border_color(if copied { accent_alpha(0.5) } else { white_alpha(0.12) })
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if copied { c_accent() } else { c_text() })
                    .on_click(cx.listener(|this, _, _, cx| this.copy_visible(cx)))
                    .child(if copied { "Скопировано" } else { "Copy" }),
            )
            .child(
                div()
                    .id("logs-show")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(26.))
                    .px(px(12.))
                    .rounded(px(7.))
                    .bg(white_alpha(0.06))
                    .border_1()
                    .border_color(white_alpha(0.12))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(c_text())
                    // Превью: no-op. В проде — открыть Finder/Explorer с выделением файла.
                    .on_click(cx.listener(|_, _, _, cx| cx.notify()))
                    .child(show_in_label()),
            )
    }
}
