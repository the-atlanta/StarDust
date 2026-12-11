//! Первый запуск (`OnboardingScreen.tsx`): выбор «Красиво» / «Экономно».
//!
//! Блок «Папка данных» оригинала не показан: в протоколе ядра нет
//! вызова переноса каталога, а делать вид, что папка выбрана, нельзя.

use std::time::Duration;

use gpui::{Animation, AnimationExt, Div, Hsla, Stateful};

use super::{dialog_parts::*, *};

fn marker() -> std::path::PathBuf {
    crate::skin::cache_dir().with_file_name("gpui-onboarded")
}

pub(crate) fn needed() -> bool {
    crate::env_gate::var("STARDUST_GPUI_SCREEN").as_deref() == Some("onboarding") || !marker().exists()
}

fn orb(color: gpui::Rgba, phase: f32, reverse: bool) -> impl IntoElement {
    div().absolute().left(relative(0.5)).top(relative(0.5)).size(px(0.)).child(
        div().absolute().size(px(26.)).rounded_full().bg(color).shadow(vec![theme::glow_shadow(Hsla::from(color), 0., 4., 0.)]).with_animation(
            ("orb", phase as usize + usize::from(reverse)),
            Animation::new(Duration::from_secs(3)).repeat(),
            move |d, t| {
                let angle = (t + phase) * std::f32::consts::TAU * if reverse { -1. } else { 1. };
                d.left(px(18. * angle.cos() - 13.)).top(px(18. * angle.sin() - 13.))
            },
        ),
    )
}

impl HomeView {
    fn choice(&self, id: &'static str, on: bool, title: &'static str, desc: &'static str, visual: Div, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(id)
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .py(px(18.))
            .rounded(px(theme::RADIUS))
            .border_1()
            .border_color(if on { gpui::transparent_black() } else { Hsla::from(theme::glass_border()) })
            .bg(if on { theme::glass_strong() } else { theme::glass() })
            .when(on, |d| d.shadow(theme::glow()))
            .cursor_pointer()
            .active(|s| s.opacity(0.9))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.animations_on = id == "choice-anim";
                this.core.send(Command::SetAnimations(this.animations_on));
                cx.notify();
            }))
            .child(visual)
            .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).text_color(theme::text()).child(title))
            .child(div().text_size(px(12.)).line_height(px(17.)).text_color(theme::muted()).child(desc))
    }

    pub(crate) fn onboarding_screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let visual = || div().w_full().h(px(56.)).rounded(px(10.)).bg(theme::black_alpha(0.25)).relative().overflow_hidden().flex().items_center().justify_center().gap(px(6.));
        let bar = |h: f32| div().w(px(8.)).h(px(h)).rounded(px(4.)).bg(theme::muted());
        let anim = visual().child(orb(theme::accent(), 0., false)).child(orb(theme::accent_2(), 0.5, true));
        let calm = visual().child(bar(18.)).child(bar(30.)).child(bar(22.));
        let on = self.animations_on;
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(460.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.))
                    .p(px(32.))
                    .child(div().text_size(px(28.)).line_height(px(34.)).font_weight(FontWeight::EXTRA_BOLD).text_color(theme::accent()).child("Добро пожаловать"))
                    .child(
                        div().w(px(360.)).text_center().text_size(px(14.)).line_height(px(20.)).text_color(theme::muted())
                            .child("Выберите, как лаунчеру выглядеть и двигаться. Позже это можно изменить в настройках."),
                    )
                    .child(
                        div().w_full().flex().gap(px(14.)).mt(px(12.)).mb(px(4.))
                            .child(self.choice("choice-anim", on, "Красиво", "Плавные анимации и живой фон", anim, cx))
                            .child(self.choice("choice-calm", !on, "Экономно", "Без анимаций, меньше нагрузка", calm, cx)),
                    )
                    .child(div().w(px(200.)).mt(px(8.)).child(btn("onboarding-go", "Продолжить", Kind::Primary, true, {
                        let entity = cx.entity();
                        move |_, cx| {
                            entity.update(cx, |this, cx| {
                                if let Err(error) = std::fs::write(marker(), "1") {
                                    eprintln!("onboarding marker not saved: {error}");
                                }
                                this.onboarding = false;
                                cx.notify();
                            })
                        }
                    }).w_full())),
            )
            .into_any_element()
    }
}
