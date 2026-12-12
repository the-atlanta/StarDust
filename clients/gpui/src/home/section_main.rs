//! Разделы «Интерфейс» и «Логи» (раздел «Игра» — section_game).

use super::*;
use super::ui;


impl HomeView {
    pub(crate) fn interface_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let entity = cx.entity();
        let theme_pick = {
            let entity = entity.clone();
            move |i: usize, _: &mut Window, cx: &mut gpui::App| entity.update(cx, |this, cx| {
                this.prefs.theme = i;
                this.apply_appearance(cx);
            })
        };
        let accent_pick = move |i: usize, _: &mut Window, cx: &mut gpui::App| entity.update(cx, |this, cx| {
            this.prefs.accent = i;
            this.accent_open = false;
            this.apply_appearance(cx);
        });
        let group = |title: &'static str| div().flex().flex_col().gap(px(8.)).child(ui::caption(title).text_size(px(13.)));
        // Смена дизайна: ядро отказывает без force, когда остановка небезопасна.
        let unsafe_switch = self.core.state().action_error
            .as_deref()
            .is_some_and(|error| error.contains("unsafe_to_stop"));
        let switch_button = |id: &'static str, label: &'static str, force: bool, cx: &mut Context<Self>| {
            ui::button(id, label, false).h(px(36.)).on_click(cx.listener(move |this, _, _, cx| {
                this.core.send(Command::SwitchDesign { force });
                cx.notify();
            }))
        };
        // Переключение на нативный дизайн есть только на macOS.
        // В сравнении с оригиналом блока нет: у него на Windows переключать нечего.
        let switchable = cfg!(target_os = "macos") || (cfg!(windows) && !super::fixture::enabled());
        let design = switchable.then(|| {
            group("Дизайн")
                .child(ui::caption("Ядро безопасно остановит этот лаунчер и откроет новый дизайн. Игра и загрузки не затрагиваются."))
                .child(switch_button("switch-native-design", "Переключить на новый дизайн", false, cx))
                .when(unsafe_switch, |g| {
                    g.child(ui::caption("Сейчас переключение небезопасно: идёт игра или операция."))
                        .child(switch_button("switch-native-design-force", "Принудительно переключить", true, cx))
                })
                .into_any_element()
        });
        let mut rows = vec![
            group("Тема")
                .child(ui::segmented("theme", &["Классическая", "AMOLED"], self.prefs.theme, theme_pick))
                .child(ui::caption("AMOLED — строгий монохром: однотонные серые фоны и чистый чёрный."))
                .into_any_element(),
            group("Акцент")
                // `.accent-color-input`: кружок 28px внутри переключателя, поля 8 и 4.
                .child(ui::segmented("accent", &["Фиолетовый", "Золотой", "Свой"], self.prefs.accent, accent_pick)
                    .when(self.prefs.accent == 2, |d| d.child(
                        div()
                            .id("accent-color")
                            .ml(px(4.))
                            .size(px(28.))
                            .flex_shrink_0()
                            .my_auto()
                            .p(px(2.))
                            .rounded_full()
                            .border_1()
                            .border_color(theme::glass_border_strong())
                            .cursor_pointer()
                            .child(div().size_full().rounded_full().bg(gpui::rgb(theme::custom_hex())))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.accent_open = !this.accent_open;
                                cx.notify();
                            })),
                    )))
                .when(self.prefs.accent == 2 && self.accent_open, |d| d.child(self.accent_picker(cx)))
                .into_any_element(),
            ui::toggle_row("animations", "Анимации", "Живой фон и плавные переходы. Отключите для экономии ресурсов.", self.animations_on,
                cx.listener(|this, _, _, cx| {
                    this.animations_on = !this.animations_on;
                    this.core.send(Command::SetAnimations(this.animations_on));
                    cx.notify();
                }))
                .into_any_element(),
            ui::toggle_row("skin3d", "3D-модель скина", "Отключите для экономии ресурсов (плоская аватарка вместо 3D).", self.prefs.skin3d,
                cx.listener(|this, _, _, cx| {
                    this.prefs.skin3d = !this.prefs.skin3d;
                    cx.notify();
                }))
                .into_any_element(),
        ];
        rows.extend(design);
        rows
    }

    pub(crate) fn logs_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = |id: &'static str, label: &'static str, primary: bool, cx: &mut Context<Self>| {
            ui::button(id, label, primary).h(px(36.)).on_click(cx.listener(|this, _, _, cx| {
                this.logs_open = true;
                cx.notify();
            }))
        };
        let card = |title: &'static str, note: &'static str, buttons: Vec<AnyElement>| {
            ui::panel()
                .child(ui::heading(title))
                .child(ui::caption(note))
                .child(div().flex().gap(px(8.)).pt(px(8.)).children(buttons))
                .into_any_element()
        };
        let folder_button = |id: &'static str, label: &'static str, path: String, cx: &mut Context<Self>| {
            ui::button(id, label, false).h(px(36.)).on_click(cx.listener(move |_, _, _, _| {
                super::open_folder::open_folder(&path);
            }))
        };
        let mut launcher_buttons = vec![open("log-launcher", "Лог лаунчера", false, cx).into_any_element()];
        if let Some(dir) = self.state.core_log_path.as_deref().and_then(super::open_folder::parent_dir) {
            launcher_buttons.push(folder_button("folder-launcher", "Открыть папку", dir, cx).into_any_element());
        }
        let mut game_buttons = vec![
            open("log-latest", "Лог игры (latest.log)", false, cx).into_any_element(),
            open("log-debug", "Отладочный лог", false, cx).into_any_element(),
        ];
        if let Some(dir) = &self.state.data_dir {
            game_buttons.push(folder_button("folder-game", "Открыть папку данных", dir.clone(), cx).into_any_element());
        }
        vec![
            card("Логи лаунчера", "Диагностика запуска, загрузок и ошибок лаунчера.", launcher_buttons),
            card("Логи Minecraft", "latest.log и debug.log из папки игры.", game_buttons),
            card("Подробные логи", "Лаунчер и оба лога Minecraft в одном окне.", vec![
                open("log-all", "Все логи", true, cx).into_any_element(),
                ui::button("crash-history", "История крашей", false).h(px(36.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.crashes_open = true;
                        cx.notify();
                    }))
                    .into_any_element(),
            ]),
        ]
    }
}
