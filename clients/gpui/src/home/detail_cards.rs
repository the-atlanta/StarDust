use super::*;

impl HomeView {
    /// `.hero__info-row`: три glass-карточки, gap 12.
    pub(crate) fn info_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        fade_in(
            "enter-info",
            80,
            div()
                .flex()
                .gap(px(12.))
                .child(self.stats_card())
                .child(self.server_card(cx))
                .child(self.build_card(cx)),
        )
    }

    pub(crate) fn stats_card(&self) -> impl IntoElement {
        glass_card()
            .flex_1()
            .gap(px(10.))
            .px(px(20.))
            .py(px(14.))
            .shadow(theme::shadow())
            .child(card_title("СТАТИСТИКА"))
            .child(stat_block(
                self.profile.playtime_label.clone(),
                "В ИГРЕ",
            ))
            // Как в оригинале: без значения блока нет (ядро его пока не отдаёт).
            .when(self.profile.last_join_label != profile::DASH, |card| {
                card.child(stat_block(self.profile.last_join_label.clone(), "ПОСЛЕДНИЙ ЗАХОД"))
            })
    }

    pub(crate) fn server_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let server = &self.profile.server;
        let ping = server.ping_ms;

        glass_card()
            .flex_1()
            .relative()
            .gap(px(10.))
            .px(px(20.))
            .py(px(14.))
            .shadow(theme::shadow())
            .child(
                div()
                    .absolute()
                    .top(px(10.))
                    .right(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(icon_button(
                        "server-map",
                        "icons/map.svg",
                        &self.focus_map,
                        cx.listener(|this, _, window, _| {
                            window.focus(&this.focus_map);
                            // TODO: открыть карту сервера (MapService).
                        }),
                    ))
                    .child(icon_button(
                        "server-members",
                        "icons/members.svg",
                        &self.focus_members,
                        cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus_members);
                            this.players_open = true;
                            cx.notify();
                        }),
                    )),
            )
            .child(card_title("СЕРВЕР"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(4.))
                            .child(status_value(self.profile.server_status(), server.online))
                            // Цвет пинга по оригинальной логике pingColor.
                            .when_some(ping, |this, ping| {
                                this.child(
                                    div()
                                        .text_size(px(20.))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .line_height(px(22.))
                                        .text_color(profile::ping_color(Some(ping)))
                                        .child(format!("· {ping}мс")),
                                )
                            }),
                    )
                    .child(stat_label("СТАТУС")),
            )
            .when_some(server.players, |this, players| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .child(stat_value(players.to_string()))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme::text_alpha(0.5))
                                        .children(server.max_players.map(|max| format!("/{max}"))),
                                ),
                        )
                        .child(stat_label("ИГРОКОВ")),
                )
            })
    }

    pub(crate) fn build_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        glass_card()
            .flex_1()
            .relative()
            .gap(px(10.))
            .px(px(20.))
            .py(px(14.))
            .shadow(theme::shadow())
            .child(
                div()
                    .absolute()
                    .top(px(10.))
                    .right(px(10.))
                    .child(icon_button(
                        "build-settings",
                        "icons/settings.svg",
                        &self.focus_build,
                        cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus_build);
                            this.open(Screen::Build(0), cx);
                        }),
                    )),
            )
            .child(card_title("СБОРКА"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(stat_value(match self.profile.total_mods {
                        Some(total) => format!("Всего модов: {total}"),
                        None => format!("Всего модов: {}", profile::DASH),
                    }))
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::muted())
                            .child(match &self.state.mods {
                                Some(mods) => format!(
                                    "Опциональных: {} из {}",
                                    mods.iter().filter(|m| m.optional && m.enabled).count(),
                                    mods.iter().filter(|m| m.optional).count()
                                ),
                                None => self.profile.build_caption.clone(),
                            }),
                    )
                    .children(self.profile.warnings.iter().map(|warning| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::amber())
                            .child("⚠")
                            .child(warning.clone())
                    })),
            )
    }

    // ── Кнопка Play ─────────────────────────────────────────────
}
