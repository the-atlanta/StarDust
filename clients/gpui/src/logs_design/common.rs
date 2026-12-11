use super::*;

impl LogsView {
    pub(crate) fn titlebar(&self) -> impl IntoElement {
        div()
            .h(px(38.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .bg(rgba(0x060810cc))
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(div().w(px(78.)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_alpha(0.82))
                    .child(SharedString::from(format!("StarDust — Логи · превью {}", self.variant.title()))),
            )
            .child(div().w(px(78.)).flex_shrink_0())
    }

    pub(crate) fn search_box(&self, cx: &mut Context<Self>, window: &mut Window, width: f32, mono: bool) -> impl IntoElement {
        let focused = self.focus_search.is_focused(window);
        let shown: String = if self.query.is_empty() {
            "Поиск по логу…".to_string()
        } else if focused {
            format!("{}|", self.query)
        } else {
            self.query.clone()
        };
        let color = if self.query.is_empty() { c_dim() } else { c_text() };
        let mut base = div()
            .id("logs-search")
            .track_focus(&self.focus_search)
            .w(px(width))
            .h(px(32.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(10.))
            .rounded(px(9.))
            .overflow_hidden()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, _| {
                window.focus(&this.focus_search.clone());
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                this.on_search_key(event, cx);
            }));
        base = match self.variant {
            Variant::Flow => base.bg(rgb(0x141418)).border_1().border_color(if focused { Hsla::from(c_accent()).opacity(0.55) } else { white_alpha(0.12) }),
            Variant::Console => base.bg(white_alpha(0.06)).border_1().border_color(if focused { Hsla::from(c_console_blue()).opacity(0.8) } else { white_alpha(0.1) }),
            Variant::Glass => base.bg(white_alpha(0.05)).border_1().border_color(if focused { accent_alpha(0.55) } else { Hsla::from(c_glass_border()) }),
        };
        let mut text_div = div()
            .text_size(px(if mono { 12. } else { 13. }))
            .text_color(color)
            .overflow_hidden()
            .text_ellipsis();
        if mono {
            text_div = text_div.font_family("Menlo");
        }
        base.child(text_div.child(SharedString::from(shown)))
    }

    pub(crate) fn regex_chip(&self, cx: &mut Context<Self>, mono: bool) -> impl IntoElement {
        let on = self.regex;
        let (bg, fg, border) = if on {
            (accent_alpha(0.18), c_accent(), accent_alpha(0.5))
        } else {
            (white_alpha(0.04), c_muted(), white_alpha(0.12))
        };
        let mut chip = div()
            .id("logs-regex")
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(32.))
            .px(px(10.))
            .rounded(px(9.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .cursor_pointer()
            .text_size(px(if mono { 11. } else { 12. }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.regex = !this.regex;
                cx.notify();
            }))
            .child(
                div()
                    .w(px(8.))
                    .h(px(8.))
                    .rounded_full()
                    .bg(if on { c_accent() } else { c_dim() }),
            )
            .text_color(fg);
        if mono {
            chip = chip.font_family("Menlo");
        }
        chip.child("Regex")
    }

    pub(crate) fn follow_toggle(&self, cx: &mut Context<Self>, mono: bool) -> impl IntoElement {
        let on = self.follow;
        let mut el = div()
            .id("logs-follow")
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(32.))
            .px(px(11.))
            .rounded(px(9.))
            .border_1()
            .border_color(if on { accent_alpha(0.5) } else { white_alpha(0.12) })
            .bg(if on { accent_alpha(0.16) } else { white_alpha(0.04) })
            .cursor_pointer()
            .text_size(px(if mono { 11. } else { 12. }))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if on { c_accent() } else { c_muted() })
            .on_click(cx.listener(|this, _, _, cx| {
                this.follow = !this.follow;
                cx.notify();
            }))
            .child(
                div()
                    .w(px(8.))
                    .h(px(8.))
                    .rounded_full()
                    .bg(if on { rgb(0x7ee0b0) } else { c_dim() }),
            )
            .child("Follow");
        if mono {
            el = el.font_family("Menlo");
        }
        el
    }

    // ── Вариант A: Console ────────────────────────────────────────
}
