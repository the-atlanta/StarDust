//! Экран входа и регистрации 1:1 с `LoginScreen.tsx`.

use super::ui;
use super::*;
use crate::core_link::LinkStatus;
use crate::input::{Submit, TextInput};

pub(crate) struct LoginForm {
    username: gpui::Entity<TextInput>,
    password: gpui::Entity<TextInput>,
    confirm: gpui::Entity<TextInput>,
    code: gpui::Entity<TextInput>,
    register: bool,
    /// Проверка до обращения к ядру.
    error: Option<&'static str>,
}

impl LoginForm {
    pub fn new(cx: &mut Context<HomeView>) -> Self {
        let mut input = |placeholder, password, cx: &mut Context<HomeView>| {
            let entity = cx.new(|cx| TextInput::new(placeholder, password, cx));
            cx.subscribe(&entity, |this: &mut HomeView, _, _: &Submit, cx| this.submit_login(cx)).detach();
            entity
        };
        Self {
            username: input("Имя игрока", false, cx),
            password: input("••••••••", true, cx),
            confirm: input("••••••••", true, cx),
            code: input("123456", false, cx),
            register: false,
            error: None,
        }
    }
}

impl HomeView {
    /// Экран входа вместо главного: ядро отвечает, а сессии нет.
    pub(crate) fn needs_login(&self) -> bool {
        self.state.link == LinkStatus::Up && self.state.session.as_ref().is_some_and(|s| !s.authenticated)
    }

    fn submit_login(&mut self, cx: &mut Context<Self>) {
        if !self.needs_login() || self.state.auth.busy && self.state.auth.waiting.is_none() {
            return;
        }
        let form = &mut self.login;
        form.error = None;
        if let Some(operation_id) = self.state.auth.waiting.clone() {
            let code = form.code.read(cx).text().trim().to_string();
            if !code.is_empty() {
                self.core.send(Command::SubmitCode { operation_id, code });
            }
            return;
        }
        let username = form.username.read(cx).text().trim().to_string();
        let password = form.password.read(cx).text().to_string();
        if username.is_empty() || password.is_empty() {
            form.error = Some("Введите логин и пароль");
        } else if !form.register {
            self.core.send(Command::Login { username, password });
        } else if password != form.confirm.read(cx).text() {
            form.error = Some("Пароли не совпадают");
        } else {
            self.core.send(Command::Register { username, password });
        }
        cx.notify();
    }

    fn passwordless(&mut self, cx: &mut Context<Self>) {
        let username = self.login.username.read(cx).text().trim().to_string();
        self.login.error = username.is_empty().then_some("Введите логин");
        if !username.is_empty() {
            self.core.send(Command::Passwordless { username });
        }
        cx.notify();
    }

    pub(crate) fn login_screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let auth = &self.state.auth;
        let form = &self.login;
        let waiting = auth.waiting.clone();
        let subtitle = match &waiting {
            Some(_) => auth.hint.clone().unwrap_or_else(|| "Нажмите кнопку в Telegram, чтобы подтвердить".into()),
            None if form.register => "Создайте аккаунт".into(),
            None => "Войдите, чтобы продолжить".into(),
        };
        let field = |label: &'static str, input: &gpui::Entity<TextInput>| {
            div().flex().flex_col().gap(px(8.)).child(ui::caption(label).text_size(px(13.))).child(input.clone())
        };
        let error = form.error.map(str::to_string).or(auth.error.clone());
        let alert = error.map(|text| {
            div()
                .px(px(12.))
                .py(px(9.))
                .rounded(px(theme::RADIUS_SM))
                .border_1()
                .border_color(gpui::rgba(0xff7a8a4d))
                .bg(gpui::rgba(0xff7a8a1f))
                .text_size(px(13.))
                .text_color(theme::danger())
                .child(text)
        });
        let card = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w(px(296.))
            .p(px(20.))
            .rounded(px(theme::RADIUS))
            .border_1()
            .border_color(theme::glass_border())
            .bg(theme::glass());
        let card = if let Some(operation_id) = waiting.clone() {
            card.child(ui::caption("Подтвердите вход: ожидаем ответ из Telegram…").text_size(px(13.)))
                .child(field("Или введите код из Telegram", &form.code))
                .child(ui::button("login-code", "Подтвердить кодом", true).on_click(cx.listener(|this, _, _, cx| this.submit_login(cx))))
                .children(alert)
                .child(ui::button("login-cancel", "Отмена", false).on_click(cx.listener(move |this, _, _, _| {
                    this.core.send(Command::CancelAuth { operation_id: operation_id.clone() });
                })))
        } else {
            let label = match (form.register, auth.busy) {
                (false, false) => "Войти",
                (false, true) => "Вход…",
                (true, false) => "Зарегистрироваться",
                (true, true) => "Создание…",
            };
            card.child(field("Логин", &form.username))
                .child(field("Пароль", &form.password))
                .when(form.register, |card| card.child(field("Повторите пароль", &form.confirm)))
                .children(alert)
                .child(ui::button("login-submit", label, true).on_click(cx.listener(|this, _, _, cx| this.submit_login(cx))))
                .when(!form.register, |card| {
                    card.child(div().flex().justify_center().child(
                        ui::button("login-passwordless", "Войти без пароля", false)
                            .on_click(cx.listener(|this, _, _, cx| this.passwordless(cx))),
                    ))
                })
        };
        let entity = cx.entity();
        let tabs = ui::segmented("login-tabs", &["Вход", "Регистрация"], usize::from(form.register), move |i, _, cx| {
            entity.update(cx, |this, cx| {
                this.login.register = i == 1;
                this.login.error = None;
                cx.notify();
            })
        });
        div()
            .flex()
            .flex_1()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .child(div().text_size(px(24.)).font_weight(FontWeight::EXTRA_BOLD).text_color(theme::accent()).child("StarDust"))
            .child(ui::caption(subtitle).text_size(px(15.)))
            .when(waiting.is_none(), |d| d.child(div().w(px(296.)).child(tabs)))
            .child(card)
            .into_any_element()
    }
}
