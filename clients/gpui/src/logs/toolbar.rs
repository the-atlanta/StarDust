use super::*;

impl LogsView {
    pub(crate) fn chip_level(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let level = Level::ALL[index];
        let on = self.levels[index];
        div()
            .id(("level-chip", index))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(24.))
            .px(px(9.))
            .rounded_full()
            .border_1()
            .border_color(if on { Hsla::from(level.color()).opacity(0.55) } else { Hsla::from(theme::glass_border()) })
            .bg(if on { Hsla::from(level.color()).opacity(0.14) } else { theme::white_alpha(0.03) })
            .cursor_pointer()
            .text_size(px(10.5))
            .font_family(mono_font())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if on { level.color() } else { Hsla::from(theme::muted()) })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_level(index);
                cx.notify();
            }))
            .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(if on { level.color() } else { Hsla::from(theme::muted()) }))
            .child(level.label())
    }

    pub(crate) fn source_button(&self, id: &'static str, value: SourceFilter, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.source == value;
        div()
            .id(id)
            .flex()
            .items_center()
            .h(px(24.))
            .px(px(10.))
            .rounded_full()
            .cursor_pointer()
            .bg(if active { Hsla::from(theme::surface_active()) } else { theme::white_alpha(0.) })
            .text_size(px(11.))
            .font_family(mono_font())
            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .text_color(if active { Hsla::from(theme::text()) } else { Hsla::from(theme::muted()) })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.source = value;
                cx.notify();
            }))
            .child(value.label())
    }

    pub(crate) fn toolbar_button(
        &self,
        id: &'static str,
        label: SharedString,
        active: bool,
        action: ToolbarAction,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_shrink_0()
            .flex()
            .items_center()
            .h(px(26.))
            .px(px(11.))
            .rounded(px(8.))
            .bg(if active { Hsla::from(theme::accent_alpha(0.18)) } else { theme::white_alpha(0.06) })
            .border_1()
            .border_color(if active { Hsla::from(theme::accent_alpha(0.5)) } else { Hsla::from(theme::glass_border()) })
            .cursor_pointer()
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if active { Hsla::from(theme::accent()) } else { Hsla::from(theme::text()) })
            .on_click(cx.listener(move |this, _, _, cx| {
                match action {
                    ToolbarAction::Pause => this.paused = !this.paused,
                    ToolbarAction::Clear => this.clear(),
                    ToolbarAction::Follow => {
                        this.follow = !this.follow;
                        this.stuck_at = None;
                    }
                    ToolbarAction::Copy => this.copy_visible(cx),
                    ToolbarAction::Show => this.show_in_folder(),
                }
                cx.notify();
            }))
            .child(label)
    }

    pub(crate) fn search_box(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focused = self.focus_handle.is_focused(window);
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(26.))
            .px(px(9.))
            .rounded(px(8.))
            .bg(rgb(0x141418))
            .border_1()
            .border_color(if focused { Hsla::from(theme::accent_alpha(0.55)) } else { theme::white_alpha(0.12) })
            .child(div().text_size(px(11.)).text_color(theme::muted()).child("⌕"))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .items_center()
                    .track_focus(&self.focus_handle(cx))
                    .on_key_down(cx.listener(Self::on_key))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus_handle);
                            let offset = this.index_for_mouse_position(event.position);
                            this.move_to(offset);
                            this.is_selecting = true;
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, _| this.is_selecting = false),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        if this.is_selecting {
                            let offset = this.index_for_mouse_position(event.position);
                            this.select_to(offset);
                            cx.notify();
                        }
                    }))
                    .child(SearchTextElement { view: entity }),
            )
            .when(!self.query.is_empty(), |this| {
                this.child(
                    div()
                        .id("clear-search")
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(theme::muted())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.replace_text_in_range(None, "", window, cx);
                        }))
                        .child("×"),
                )
            })
    }

    pub(crate) fn regex_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.regex_on;
        div()
            .id("regex-toggle")
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(26.))
            .px(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .bg(if on { Hsla::from(theme::accent_alpha(0.16)) } else { theme::white_alpha(0.04) })
            .border_1()
            .border_color(if on { Hsla::from(theme::accent_alpha(0.5)) } else { Hsla::from(theme::glass_border()) })
            .on_click(cx.listener(|this, _, _, cx| {
                this.regex_on = !this.regex_on;
                this.refresh_search();
                cx.notify();
            }))
            .child(
                div()
                    .w(px(12.))
                    .h(px(12.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if on { Hsla::from(theme::accent()) } else { Hsla::from(theme::glass_border()) })
                    .bg(if on { Hsla::from(theme::accent()) } else { gpui::transparent_black() })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(9.))
                    .text_color(rgb(0x191226))
                    .child(if on { "✓" } else { "" }),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .font_family(mono_font())
                    .text_color(if on { Hsla::from(theme::accent()) } else { Hsla::from(theme::muted()) })
                    .child("Regex"),
            )
    }
}
