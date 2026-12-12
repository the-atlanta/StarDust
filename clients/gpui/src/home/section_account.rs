//! Раздел «О лаунчере».

use super::*;
use super::ui;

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
        let updates = ui::panel()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::heading("Обновления"))
                    .child(ui::button("check-updates", "Проверить обновления", false).h(px(36.))),
            )
            .child(ui::toggle_row("auto-update", "Автообновление лаунчера", "Проверять и устанавливать обновления автоматически", self.prefs.auto_update,
                cx.listener(|this, _, _, cx| {
                    this.prefs.auto_update = !this.prefs.auto_update;
                    cx.notify();
                })));
        let data = ui::panel()
            .gap(px(10.))
            .child(ui::heading("Расположение данных"))
            .child(ui::caption("Игра, скачанная Java, кеш и настройки. Перенос копирует все файлы и работает между дисками."))
            .child(ui::caption(data_dir).font_family(crate::platform::MONO))
            .child(ui::button("change-dir", "Изменить папку", false).h(px(33.)));
        let info = ui::panel()
            .child(ui::info_row("Режим", "Установленный"))
            .child(ui::info_row("Папка exe", exe_dir.display().to_string()))
            .child(ui::info_row("portable.txt", portable))
            .child(ui::info_row("Версия", version))
            .when(crate::env_gate::developer_details_visible(self.developer_mode), |d| {
                d.child(ui::info_row("UI", format!("GPUI {}", env!("STARDUST_DEP_GPUI"))))
            });
        let mut out = vec![
            updates.into_any_element(),
            data.into_any_element(),
            ui::button("reset", "Сбросить настройки лаунчера", false).h(px(36.)).flex_shrink_0().into_any_element(),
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
