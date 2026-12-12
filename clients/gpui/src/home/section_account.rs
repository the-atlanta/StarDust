//! Раздел «О лаунчере».

use super::*;
use super::ui;
use crate::core_link::state::UpdateCheck;

impl HomeView {
    pub(crate) fn about_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let data_dir = self.state.data_dir.clone().unwrap_or_else(|| {
            crate::skin::cache_dir().parent().map(|p| p.display().to_string()).unwrap_or_default()
        });
        // В сравнении с оригиналом - те же значения, что отдаёт его подмена.
        let exe_dir = if super::fixture::enabled() {
            "C:\\app".into()
        } else {
            std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default()
        };
        let exe_dir: std::path::PathBuf = exe_dir;
        let portable = if exe_dir.join("portable.txt").exists() { "найден" } else { "не найден" };
        let version = if super::fixture::enabled() { "1.0.49".to_string() } else { crate::env_gate::build_version_label() };
        let data_open = data_dir.clone();
        let updates = ui::panel()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::heading("Обновления"))
                    .child({
                        let checking = self.state.update_check == Some(UpdateCheck::Checking);
                        ui::button("check-updates", if checking { "Проверка…" } else { "Проверить обновления" }, false)
                            .h(px(36.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !checking {
                                    this.core.send(Command::CheckUpdate);
                                    cx.notify();
                                }
                            }))
                    }),
            )
            .child(ui::toggle_row("auto-update", "Автообновление лаунчера", "Проверять и устанавливать обновления автоматически", self.prefs.auto_update,
                cx.listener(|this, _, _, cx| {
                    this.prefs.auto_update = !this.prefs.auto_update;
                    cx.notify();
                })))
            .children(match &self.state.update_check {
                Some(UpdateCheck::Latest) => Some(ui::caption("Установлена последняя версия.")),
                Some(UpdateCheck::Available(v)) => Some(ui::caption(format!("Доступна версия {v}."))),
                Some(UpdateCheck::Failed(e)) => Some(ui::caption(format!("Ошибка: {e}"))),
                _ => None,
            });
        let data = ui::panel()
            .p(px(15.))
            .gap(px(12.))
            .child(div().flex().flex_col().gap(px(3.))
                .child(ui::heading("Расположение данных").font_weight(FontWeight::SEMIBOLD))
                .child(ui::caption("Игра, скачанная Java, кеш и настройки. Перенос копирует все файлы и работает между дисками.").line_height(px(17.))))
            .child(ui::caption(data_dir).font_family(crate::platform::MONO)
                .id("data-dir")
                .cursor_pointer()
                .hover(|s| s.bg(theme::white_alpha(0.06)))
                .on_click(move |_, _, _| super::open_folder::open_folder(&data_open)))
            .child(ui::button("change-dir", "Изменить папку", false).h(px(33.)));
        // `.info-card`: строки по высоте содержимого, значения - плашками и ссылкой.
        let row = |label: &'static str, value: AnyElement| {
            div().flex().items_center().justify_between().gap(px(16.)).text_size(px(13.)).line_height(px(17.))
                .child(div().text_color(theme::muted()).child(label))
                .child(value)
        };
        let exe_text = exe_dir.display().to_string();
        let exe_open = exe_text.clone();
        let exe_link = div()
            .id("exe-dir")
            .cursor_pointer()
            .font_family(crate::platform::MONO)
            .text_size(px(12.))
            .text_color(theme::accent())
            .on_click(move |_, _, _| super::open_folder::open_folder(&exe_open))
            .child(exe_text);
        let info = ui::panel()
            .px(px(18.))
            .py(px(16.))
            .gap(px(12.))
            .child(row("Режим", ui::badge("Установленный", true).into_any_element()))
            .child(row("Папка exe", exe_link.into_any_element()))
            .child(row("portable.txt", ui::badge(portable, false).into_any_element()))
            .child(row("Версия", div().text_color(theme::text()).child(version).into_any_element()))
            .when(crate::env_gate::developer_details_visible(self.developer_mode), |d| {
                d.child(ui::info_row("UI", format!("GPUI {}", env!("STARDUST_DEP_GPUI"))))
            });
        let mut out = vec![
            updates.into_any_element(),
            data.into_any_element(),
            ui::button("reset", "Сбросить настройки лаунчера", false).h(px(36.)).flex_shrink_0()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.dialog = Some(super::dialogs::reset_dialog());
                    cx.notify();
                }))
                .into_any_element(),
            info.into_any_element(),
            ui::toggle_row("developer-mode", "Developer mode", "Подробные сведения о сборке для отладки.", self.developer_mode,
                cx.listener(|this, _, _, cx| {
                    this.developer_mode = !this.developer_mode;
                    save_developer_mode(this.developer_mode);
                    cx.notify();
                }))
                .into_any_element(),
        ];
        if crate::env_gate::developer_details_visible(self.developer_mode) {
            out.push(self.developer_panel(cx).into_any_element());
        }
        out
    }
}
