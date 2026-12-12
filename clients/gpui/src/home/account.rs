//! Раздел «Аккаунт» (`AccountSection.tsx`).

use super::ui;
use super::*;
use crate::core_link::profile::{AccountAction, Section};
use crate::input::{Submit, TextInput};

type Input = gpui::Entity<TextInput>;

pub(crate) struct AccountForm {
    name: Input,
    current: Input,
    new: Input,
    repeat: Input,
    unlink: Input,
    delete: Input,
    confirming_delete: bool,
    /// Проверка до обращения к ядру.
    error: Option<(Section, &'static str)>,
}

impl AccountForm {
    pub fn new(cx: &mut Context<HomeView>) -> Self {
        let mut input = |placeholder, password, section| {
            let entity = cx.new(|cx| TextInput::new(placeholder, password, cx));
            cx.subscribe(&entity, move |this: &mut HomeView, _, _: &Submit, cx| this.account_submit(section, cx))
                .detach();
            entity
        };
        Self {
            name: input("Новый ник", false, Section::Name),
            current: input("Текущий пароль", true, Section::Password),
            new: input("Новый пароль", true, Section::Password),
            repeat: input("Повторите новый пароль", true, Section::Password),
            unlink: input("Пароль для отключения", true, Section::Telegram),
            delete: input("Пароль для подтверждения", true, Section::Delete),
            confirming_delete: false,
            error: None,
        }
    }
}

impl HomeView {
    /// Поле «Сменить ник» начинается с текущего ника, как в оригинале.
    pub(crate) fn prefill_name(&mut self, cx: &mut Context<Self>) {
        let name = self.profile.username.clone();
        self.account.name.update(cx, |input, cx| input.set_text(&name, cx));
    }

    fn account_submit(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.state.account.busy {
            return;
        }
        let form = &self.account;
        let read = |input: &Input| input.read(cx).text().to_string();
        let action = match section {
            Section::Name => {
                let name = read(&form.name).trim().to_string();
                if name.chars().count() < 3 {
                    Err("Имя игрока: минимум 3 символа")
                } else if name == self.profile.username {
                    Err("Это уже ваш текущий ник")
                } else {
                    Ok(AccountAction::Rename(name))
                }
            }
            Section::Password => {
                let (current, new) = (read(&form.current), read(&form.new));
                if new.chars().count() < 6 {
                    Err("Пароль: минимум 6 символов")
                } else if new != read(&form.repeat) {
                    Err("Пароли не совпадают")
                } else {
                    Ok(AccountAction::Password { current, new })
                }
            }
            Section::Telegram if self.state.telegram_linked == Some(true) => {
                let password = read(&form.unlink);
                if password.is_empty() { Err("Введите пароль") } else { Ok(AccountAction::Unlink(password)) }
            }
            Section::Telegram => Ok(AccountAction::LinkTelegram),
            Section::Delete => {
                let password = read(&form.delete);
                if password.is_empty() { Err("Введите пароль для подтверждения") } else { Ok(AccountAction::Delete(password)) }
            }
            Section::Skin | Section::Nick => return,
        };
        match action {
            Ok(action) => {
                self.account.error = None;
                self.core.send(Command::Account(action));
            }
            Err(text) => self.account.error = Some((section, text)),
        }
        cx.notify();
    }

    pub(crate) fn account_note(&self, section: Section) -> Option<gpui::Div> {
        let local = self.account.error.filter(|e| e.0 == section).map(|e| (false, e.1.to_string()));
        let (ok, text) = local.or_else(|| {
            self.state.account.note.as_ref().filter(|n| n.0 == section).map(|n| (n.1, n.2.clone()))
        })?;
        let color = if ok { theme::emerald() } else { theme::danger() };
        Some(div().text_size(px(13.)).text_color(color).child(text))
    }

    pub(crate) fn account_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let form = &self.account;
        let linked = self.state.telegram_linked;
        let block = |title: &'static str| div().flex().flex_col().flex_shrink_0().gap(px(10.)).child(ui::heading(title).line_height(px(19.)));
        let button = |id: &'static str, label: &'static str, section: Section, cx: &mut Context<Self>| {
            div().flex().child(
                ui::button(id, label, true).on_click(cx.listener(move |this, _, _, cx| this.account_submit(section, cx))),
            )
        };
        let uuid = Some(self.state.account.uuid.clone()).filter(|u| !u.is_empty());
        let role = self.state.account.is_admin.map(|admin| if admin { "Администратор" } else { "Игрок" });
        // `.info-card`: отступ 16, промежуток 12, строки 17/17/19/19.
        let info = ui::panel()
            .py(px(16.))
            .gap(px(12.))
            .child(ui::info_row("Ник", self.profile.username.clone()).h(px(17.)))
            .child(ui::info_row("UUID", uuid.unwrap_or_else(|| self.profile.short_id.clone())).h(px(17.)))
            .child(chip_row("Роль", role.unwrap_or(crate::profile::DASH), ui::accent_fill(), theme::text_on_gold().into()).h(px(19.)))
            .child(match linked {
                Some(true) => chip_row("Telegram 2FA", "привязан", gpui::rgba(0x2ea043e6).into(), theme::text().into()).h(px(19.)),
                Some(false) => chip_row("Telegram 2FA", "не привязан", theme::white_alpha(0.16).into(), theme::text().into()).h(px(19.)),
                None => ui::info_row("Telegram 2FA", crate::profile::DASH),
            });

        let mut telegram = block("Telegram 2FA");
        if linked == Some(true) {
            telegram = telegram
                .child(ui::caption("Двухфакторная защита включена: при входе нужен код из Telegram.").text_size(px(15.)))
                .child(ui::caption("Пароль для отключения 2FA"))
                .child(form.unlink.clone())
                .child(button("unlink-telegram", "Отключить 2FA", Section::Telegram, cx));
        } else {
            telegram = telegram.child(
                ui::caption("Привяжите Telegram, чтобы включить вход по коду подтверждения.").text_size(px(15.)),
            );
            telegram = match self.state.account.tg_link.clone() {
                Some((code, link)) => telegram
                    .child(ui::field(format!("/start {code}"), false).font_family(crate::platform::MONO))
                    .child(div().flex().child(
                        ui::button("open-telegram", "Открыть Telegram", true).on_click(move |_, _, cx| if !super::fixture::enabled() { cx.open_url(&link) }),
                    )),
                None => telegram.child(button("link-telegram", "Привязать Telegram", Section::Telegram, cx)),
            };
        }

        let danger = |id: &'static str, label: &'static str| ui::danger_button(id, label);
        let mut delete = block("Удалить аккаунт")
            .child(ui::caption("Аккаунт и все связанные данные будут удалены безвозвратно.").text_size(px(15.)));
        delete = if form.confirming_delete {
            delete.child(form.delete.clone()).child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(ui::button("delete-cancel", "Отмена", false).on_click(cx.listener(|this, _, _, cx| {
                        this.account.confirming_delete = false;
                        this.account.delete.update(cx, |input, cx| input.set_text("", cx));
                        cx.notify();
                    })))
                    .child(danger("delete-forever", "Удалить навсегда")
                        .on_click(cx.listener(|this, _, _, cx| this.account_submit(Section::Delete, cx)))),
            )
        } else {
            delete.child(div().flex().child(danger("delete-account", "Удалить аккаунт").on_click(cx.listener(
                |this, _, _, cx| {
                    this.account.confirming_delete = true;
                    cx.notify();
                },
            ))))
        };

        vec![
            info.into_any_element(),
            block("Сменить ник")
                .child(form.name.clone())
                .children(self.account_note(Section::Name))
                .child(button("save-nick", "Сохранить ник", Section::Name, cx))
                .into_any_element(),
            block("Сменить пароль")
                .child(form.current.clone())
                .child(form.new.clone())
                .child(form.repeat.clone())
                .children(self.account_note(Section::Password))
                .child(button("change-password", "Изменить пароль", Section::Password, cx))
                .into_any_element(),
            telegram.children(self.account_note(Section::Telegram)).into_any_element(),
            delete.children(self.account_note(Section::Delete)).into_any_element(),
        ]
    }
}

/// Строка сведений со значением-плашкой (`.badge`).
fn chip_row(label: &'static str, value: &'static str, fill: gpui::Background, color: gpui::Hsla) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(23.))
        .text_size(px(13.))
        .child(div().text_color(theme::muted()).child(label))
        .child(div().px(px(8.)).rounded_full().bg(fill).text_size(px(11.)).text_color(color).child(value))
}
