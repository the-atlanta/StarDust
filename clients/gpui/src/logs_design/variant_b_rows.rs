use super::*;

impl LogsView {
    pub(crate) fn b_rows(&self, cx: &mut Context<Self>, page: &[usize]) -> impl IntoElement {
        if page.is_empty() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .font_family("Menlo")
                        .child(div().text_size(px(13.)).text_color(c_muted()).child("— no lines match filters —"))
                        .when(self.cleared, |d| d.child(self.reset_button(cx)))
                        .into_any_element(),
                )
                .into_any_element();
        }
        let rows = page.iter().map(|&idx| {
            let e = &MOCK_ENTRIES[idx];
            let is_sel = self.selected == Some(idx);
            let err_tint = e.level == Level::Error;
            let msg_color = match e.level {
                Level::Error => rgb(0xffa3ad),
                Level::Warn => rgb(0xf2cf9a),
                Level::Debug => c_muted(),
                Level::Info => rgb(0xd8dce8),
            };
            div()
                .id(("b-row", idx))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .h(px(19.))
                .flex_shrink_0()
                .cursor_pointer()
                .bg(if is_sel {
                    white_alpha(0.1)
                } else if err_tint {
                    Hsla::from(rgba(0xff3c5014))
                } else {
                    white_alpha(0.0)
                })
                .when(e.level == Level::Warn && !is_sel, |d| {
                    d.border_l_2().border_color(rgb(0xf5b945))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = Some(idx);
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(84.))
                        .flex_shrink_0()
                        .font_family("Menlo")
                        .text_size(px(11.5))
                        .text_color(c_dim())
                        .child(e.time),
                )
                .child(
                    div()
                        .w(px(48.))
                        .flex_shrink_0()
                        .font_family("Menlo")
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(e.level.color())
                        .child(e.level.label()),
                )
                .child(
                    div()
                        .w(px(44.))
                        .flex_shrink_0()
                        .font_family("Menlo")
                        .text_size(px(10.))
                        .text_color(c_dim())
                        .child(e.source.label_en()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .w(px(150.))
                        .font_family("Menlo")
                        .text_size(px(11.5))
                        .text_color(c_muted())
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(SharedString::from(format!("[{}]", e.origin))),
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
        });
        div()
            .id("b-scroll")
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .children(rows)
            .into_any_element()
    }

    pub(crate) fn b_bottombar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let paused = self.paused;
        let copied = self.copied;
        div()
            .h(px(44.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .bg(rgb(0x0e0e11))
            .border_t_1()
            .border_color(white_alpha(0.09))
            .font_family("Menlo")
            .child(
                div()
                    .id("b-pause")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .bg(if paused { Hsla::from(rgba(0xf5b94526)) } else { white_alpha(0.07) })
                    .border_1()
                    .border_color(if paused { Hsla::from(rgba(0xf5b94580)) } else { white_alpha(0.14) })
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if paused { rgb(0xf5b945) } else { c_text() })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.paused = !this.paused;
                        cx.notify();
                    }))
                    .child(if paused { "▶ Resume" } else { "❚❚ Stop" }),
            )
            .child(
                div()
                    .id("b-clear")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .bg(white_alpha(0.07))
                    .border_1()
                    .border_color(white_alpha(0.14))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(c_muted())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cleared = true;
                        cx.notify();
                    }))
                    .child("Clear"),
            )
            .child(self.follow_toggle(cx, true))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .px(px(8.))
                    .text_size(px(11.5))
                    .text_color(c_muted())
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(SharedString::from(format!("{}  ·  {}", log_path(self.source), if paused { "stream paused" } else { "tail -f" }))),
            )
            .child(
                div()
                    .id("b-copy")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .bg(if copied { accent_alpha(0.2) } else { white_alpha(0.07) })
                    .border_1()
                    .border_color(if copied { accent_alpha(0.5) } else { white_alpha(0.14) })
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if copied { c_accent() } else { c_text() })
                    .on_click(cx.listener(|this, _, _, cx| this.copy_visible(cx)))
                    .child(if copied { "Copied" } else { "Copy" }),
            )
            .child(
                div()
                    .id("b-show")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .bg(white_alpha(0.07))
                    .border_1()
                    .border_color(white_alpha(0.14))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(c_text())
                    .on_click(cx.listener(|_, _, _, cx| cx.notify()))
                    .child(show_in_label()),
            )
    }
}
