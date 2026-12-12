use super::*;

impl HomeView {
    pub(crate) fn play_button(&self, cx: &mut Context<Self>, paused: bool) -> impl IntoElement {
        let view = PlayView::from_core(&self.state);
        let phase = view.phase;
        let action = view.action.clone();
        let enabled = action.is_some();
        let show = !matches!(phase, PlayPhase::Hidden);
        let warnings = self.profile.warnings.clone();

        let button = div()
            .id("play")
            .track_focus(&self.focus_play)
            .focus(|style| style.border_color(theme::accent()))
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .w_full()
            .min_h(px(104.))
            .px(px(18.))
            .py(px(16.))
            .rounded(px(theme::RADIUS_SM))
            .bg(linear_gradient(
                135.,
                linear_color_stop(theme::play_btn_from(), 0.),
                linear_color_stop(theme::play_btn_to(), 1.),
            ))
            .hover(|style| {
                style
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(theme::play_btn_hover_from(), 0.),
                        linear_color_stop(theme::play_btn_hover_to(), 1.),
                    ))
                    // `.btn--play:hover`: 0 16px 46px -18px rgba(16,185,129,.9)
                    .shadow(vec![theme::glow_shadow(theme::emerald_alpha(0.9), 16., 46., -18.)])
            })
            .active(|style| style.opacity(0.96))
            .when(enabled, |this| this.cursor_pointer())
            .when(!enabled, |this| this.opacity(0.6))
            .on_click(cx.listener(move |this, _, window, _| {
                window.focus(&this.focus_play);
                if let Some(command) = &action {
                    this.core.send(command.clone());
                }
            }))
            // Блик `.btn--play::after` - под текстом (у текста z-index 1).
            .child(sheen(paused))
            .child(
                // `.play-button__top`: 26px/900, процент справа.
                div()
                    .relative()
                    // Движок ставит строку ниже, чем браузер: надпись оригинала на 4px выше.
                    .top(px(-4.))
                    .w_full()
                    .flex()
                    .items_center()
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(26.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(theme::text())
                            .child(view.title),
                    )
                    .child(div().flex_1().flex().justify_end().when(show, |this| {
                        this.child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::text_alpha(0.86))
                                .child(view.percent.clone()),
                        )
                    })),
            )
            .when(show, |this| {
                // `.play-button__details`: 12px/600, opacity .86.
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(2.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_alpha(0.86))
                        .child(view.stage.clone()),
                )
            })
            .children(warnings.iter().map(|warning| {
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::amber())
                    .child(warning.clone())
            }))
            .when(show, |this| this.child(progress_track(phase)));

        // `playPulse 3.2s ease-in-out infinite`: 0 12px 36px -20px
        // rgba(16,185,129,.7) ↔ 0 14px 44px -16px rgba(16,185,129,.95).
        if super::fixture::enabled() {
            button.into_any_element()
        } else if paused {
            button
                .shadow(vec![theme::glow_shadow(theme::play_alpha(0.82), 13., 40., -18.)])
                .into_any_element()
        } else {
            button
                .with_animation(
                    "play-pulse",
                    Animation::new(Duration::from_millis(3200)).repeat(),
                    |el, delta| {
                        let t = motion::ping_pong_eased(delta);
                        el.shadow(vec![theme::glow_shadow(
                            theme::play_alpha(0.7 + 0.25 * t),
                            12. + 2. * t,
                            36. + 8. * t,
                            -20. + 4. * t,
                        )])
                    },
                )
                .into_any_element()
        }
    }
}
