use super::*;

impl HomeView {
    /// На macOS старое приложение использует нативную полосу заголовка
    /// высотой 38px (`.app--macos .app__content`), traffic lights - системные.
    /// Поэтому рисуем только затемнение `rgba(6,8,16,.8)` и центрированный
    /// заголовок, оставляя 78px слева под кнопки системы.
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn titlebar(&self) -> impl IntoElement {
        super::titlebar::titlebar()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn titlebar(&self) -> impl IntoElement {
        div()
            .h(px(38.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .bg(theme::titlebar_bg())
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
                    .text_color(theme::text_alpha(0.82))
                    .child("StarDust"),
            )
            .child(div().w(px(78.)).flex_shrink_0())
    }

    // ── Шапка ────────────────────────────────────────────────────

    /// `.main__header`: padding 12×18, нижняя рамка glass-border,
    /// фон rgba(10,11,20,.4).
    pub(crate) fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(18.))
            .py(px(12.))
            .bg(theme::header_bg())
            .border_b_1()
            .border_color(theme::glass_border())
            .child(self.account_button(cx))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap(px(6.))
                    .child(ghost_button(
                        "nav-settings",
                        "Настройки",
                        &self.focus_settings,
                        cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus_settings);
                            this.screen = Screen::Settings(SettingsSection::Game);
                            cx.notify();
                        }),
                    ))
                    .child(ghost_button(
                        "nav-logout",
                        "Выйти",
                        &self.focus_logout,
                        cx.listener(|this, _, window, _| {
                            window.focus(&this.focus_logout);
                            this.core.send(Command::Logout);
                        }),
                    )),
            )
    }

    /// `.account--link`: аватар-лицо 42×42 (radius 11), ник шрифтом
    /// Minecraft с тенью, бейдж и короткий UUID.
    pub(crate) fn account_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("account")
            .track_focus(&self.focus_account)
            .focus(|style| style.border_color(theme::accent()))
            .flex()
            .items_center()
            .gap(px(12.))
            .ml(px(-6.))
            .my(px(-6.))
            .pl(px(6.))
            .pr(px(10.))
            .py(px(6.))
            .rounded(px(14.))
            .max_w(px(420.))
            .cursor_pointer()
            .hover(|style| style.bg(theme::white_alpha(0.05)))
            .active(|style| style.opacity(0.9))
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus_account);
                this.open(Screen::Settings(SettingsSection::Account), cx);
            }))
            .child(
                // `.account__avatar--skin`: стеклянный фон, скругление 11,
                // лицо из текстуры скина.
                div()
                    .w(px(42.))
                    .h(px(42.))
                    .flex_shrink_0()
                    .rounded(px(theme::RADIUS_SM))
                    .overflow_hidden()
                    .bg(theme::glass_strong())
                    .shadow(vec![theme::glow_shadow(theme::accent_alpha(0.6), 6., 20., -6.)])
                    .child(img(self.avatar.clone()).w_full().h_full().rounded(px(theme::RADIUS_SM))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .line_height(px(18.))
                            .child(super::nick::styled_nick(
                                &self.profile.username,
                                self.state.account.badge_by(self.state.account.badge),
                                self.state.account.gradient_by(self.state.account.gradient),
                                15.,
                            ))
                    )
                    .child(
                        div()
                            .font_family(crate::platform::MONO)
                            .text_size(px(12.))
                            .line_height(px(15.))
                            .text_color(theme::muted())
                            .child(self.profile.short_id.clone()),
                    ),
            )
    }

    // ── Настройки ──────────────────────────────────────────────
}
