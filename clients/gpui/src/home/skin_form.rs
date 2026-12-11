//! Вкладка «Скин»: PNG-файл или импорт с лицензии.

use super::ui;
use super::*;
use crate::core_link::profile::{AccountAction, Section};

impl HomeView {
    pub(crate) fn skin_form(
        &self,
        model_pick: impl Fn(usize, &mut Window, &mut gpui::App) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let entity = cx.entity();
        let source = ui::segmented("skin-source", &["Файл", "С лицензии"], usize::from(self.from_license), move |i, _, cx| {
            entity.update(cx, |this, cx| {
                this.from_license = i == 1;
                cx.notify();
            })
        });
        let actions = |label: &'static str, cx: &mut Context<Self>| {
            div()
                .flex()
                .justify_end()
                .gap(px(10.))
                .child(ui::button("skin-cancel", "Отмена", false)
                    .on_click(cx.listener(|this, _, _, cx| this.open(Screen::Main, cx))))
                .child(ui::button("skin-save", label, true).on_click(cx.listener(|this, _, _, cx| {
                    if this.from_license {
                        this.import_skin(cx);
                    } else {
                        this.save_skin(cx);
                    }
                })))
        };
        let form = div().flex().flex_col().gap(px(12.)).child(source);
        let form = if self.from_license {
            form.child(ui::caption("Ник или UUID лицензии").text_size(px(13.)))
                .child(self.license.clone())
                .child(ui::toggle_row("skin-sync", "Синхронизация скина", "", self.keep_synced,
                    cx.listener(|this, _, _, cx| {
                        this.keep_synced = !this.keep_synced;
                        cx.notify();
                    })))
                .child(ui::caption("Импортируем скин и плащ с официального аккаунта Mojang."))
                .child(actions("Импортировать", cx))
        } else {
            form.child(ui::caption("Модель").text_size(px(13.)))
                .child(ui::segmented("skin-model", &["Classic", "Slim"], self.prefs.model_choice, model_pick))
                .child(ui::button("pick-png", "Выбрать PNG…", false)
                    .on_click(cx.listener(|this, _, _, cx| this.pick_skin(cx))))
                .child(ui::caption("Формат: PNG 64×64. Поддерживается второй слой (шляпа, куртка)."))
                .child(actions("Сохранить", cx))
        };
        form.children(self.picked_skin.as_ref().map(|(name, _)| ui::caption(format!("Выбран файл: {name}"))))
            .children(self.account_note(Section::Skin))
    }

    fn import_skin(&mut self, cx: &mut Context<Self>) {
        let source = self.license.read(cx).text().trim().to_string();
        if !source.is_empty() {
            let keep_synced = self.keep_synced;
            self.core.send(Command::Account(AccountAction::ImportSkin { source, keep_synced }));
            cx.notify();
        }
    }
}
