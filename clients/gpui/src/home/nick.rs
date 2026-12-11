//! Оформление ника: бейдж, градиент, превью (`NickCustomizer.tsx`).

use super::ui;
use super::*;
use crate::core_link::profile::{AccountAction, Badge, Gradient, Section};

pub(crate) fn hex(color: &str) -> gpui::Rgba {
    gpui::rgb(u32::from_str_radix(color.trim_start_matches('#'), 16).unwrap_or(0xffffff))
}

/// Ник шрифтом Minecraft с бейджем и градиентом по буквам.
pub(crate) fn styled_nick(name: &str, badge: Option<&Badge>, gradient: Option<&Gradient>, size: f32) -> gpui::Div {
    let letter = move |text: String, color: gpui::Rgba| {
        div()
            .relative()
            .font_family(theme::pixel_font())
            .font_weight(FontWeight::BOLD)
            .text_size(px(size))
            .line_height(px(size + 2.))
            .child(
                div().absolute().top(px(2.)).left(px(2.)).text_color(theme::black_alpha(0.55)).child(text.clone()),
            )
            .child(div().relative().text_color(color).child(text))
    };
    let body = match gradient {
        None => div().child(letter(name.to_string(), gpui::rgb(0xffffff))),
        Some(g) => {
            let (from, to) = (hex(&g.start), hex(&g.end));
            let last = name.chars().count().saturating_sub(1).max(1) as f32;
            div().flex().children(name.chars().enumerate().map(move |(i, c)| {
                let t = i as f32 / last;
                let mix = |a: f32, b: f32| a + (b - a) * t;
                let color = gpui::Rgba { r: mix(from.r, to.r), g: mix(from.g, to.g), b: mix(from.b, to.b), a: 1. };
                letter(c.to_string(), color)
            }))
        }
    };
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(size * 0.5))
        .children(badge.map(|b| letter(b.emoji.clone(), hex(&b.color))))
        .child(body)
}

impl HomeView {
    /// Выбранное в форме, а пока ничего не трогали - то, что стоит сейчас.
    fn chosen_style(&self) -> (Option<i32>, Option<i32>) {
        self.nick_choice.unwrap_or((self.state.account.badge, self.state.account.gradient))
    }

    fn option(&self, id: (&'static str, usize), on: bool, nick: gpui::Div, note: String, pick: (Option<i32>, Option<i32>), cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .w(px(416.))
            .h(px(35.))
            .px(px(12.))
            .rounded(px(8.))
            .border_2()
            .border_color(if on { theme::accent() } else { theme::glass_border() })
            .when(on, |d| d.bg(theme::accent_alpha(0.14)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.nick_choice = Some(pick);
                cx.notify();
            }))
            .child(nick)
            .child(div().text_size(px(12.)).text_color(theme::muted()).child(note))
            .into_any_element()
    }

    pub(crate) fn nick_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let account = &self.state.account;
        let name = self.profile.username.clone();
        let (badge, gradient) = self.chosen_style();
        let (on_badge, on_gradient) = (account.badge_by(badge), account.gradient_by(gradient));
        let preview = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .p(px(18.))
            .rounded(px(8.))
            .bg(theme::black_alpha(0.25))
            .child(ui::caption("ПРЕВЬЮ:"))
            .child(styled_nick(&name, on_badge, on_gradient, 24.));
        let mut badges = vec![self.option(("badge", 0), badge.is_none(), styled_nick(&name, None, on_gradient, 15.), String::new(), (None, gradient), cx)];
        for (i, b) in account.badges.iter().enumerate() {
            let nick = styled_nick(&name, Some(b), on_gradient, 15.);
            badges.push(self.option(("badge", i + 1), badge == Some(b.id), nick, b.label.clone(), (Some(b.id), gradient), cx));
        }
        let mut gradients = vec![self.option(("gradient", 0), gradient.is_none(), styled_nick(&name, on_badge, None, 15.), "Без градиента".into(), (badge, None), cx)];
        for (i, g) in account.gradients.iter().enumerate() {
            let nick = styled_nick(&name, on_badge, Some(g), 15.);
            gradients.push(self.option(("gradient", i + 1), gradient == Some(g.id), nick, g.label.clone(), (badge, Some(g.id)), cx));
        }
        let row = |title: &'static str, items: Vec<AnyElement>| {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(ui::caption(title).text_size(px(13.)))
                .child(div().flex().flex_wrap().gap(px(6.)).children(items))
        };
        div()
            .id("nick-tab")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(18.))
            .px(px(40.))
            .py(px(36.))
            .child(preview)
            .child(row("Бейдж", badges))
            .child(row("Градиент", gradients))
            .children(self.account_note(Section::Nick))
            .child(div().flex().justify_end().child(ui::button("nick-save", "Сохранить", true).on_click(cx.listener(
                |this, _, _, cx| {
                    let (badge, gradient) = this.chosen_style();
                    this.core.send(Command::Account(AccountAction::NameStyle { badge, gradient }));
                    cx.notify();
                },
            ))))
            .into_any_element()
    }
}
