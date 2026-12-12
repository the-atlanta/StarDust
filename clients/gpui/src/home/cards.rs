use super::*;
use crate::core_link::LinkStatus;

impl HomeView {
    /// `platformGlow 4s ease-in-out infinite`: opacity .55→.85, scale 1→1.08.
    /// Картинка не перерисовывается - меняются только размеры квада.
    pub(crate) fn platform_glow(&self, paused: bool) -> impl IntoElement {
        let still = !self.animations_on;
        let image = if still { self.glow_still.clone() } else { self.glow.clone() };
        // CSS: `.hero__skin::before { bottom: 44px }` от всей колонки
        // (вьюер + кнопка), поэтому в координатах 340px-сцены это -17.
        let base = img(image.clone())
            .absolute()
            .left(px(10.))
            .bottom(px(-17.))
            .w(px(200.))
            .h(px(70.));
        if still || paused {
            // Без анимаций - полная яркость; на паузе - середина пульса.
            base.opacity(if still { 1. } else { 0.7 }).into_any_element()
        } else {
            base.with_animation(
                "platform-glow",
                Animation::new(Duration::from_secs(4)).repeat(),
                move |_, delta| {
                    let t = motion::ping_pong_eased(delta);
                    let scale = 1. + 0.08 * t;
                    let width = 200. * scale;
                    let height = 70. * scale;
                    img(image.clone())
                        .absolute()
                        .left(px(10. - (width - 200.) / 2.))
                        .bottom(px(-17. - (height - 70.) / 2.))
                        .w(px(width))
                        .h(px(height))
                        .opacity(0.55 + 0.3 * t)
                },
            )
            .into_any_element()
        }
    }

    /// `.hero__launch-card`: flex column, justify center, gap 14.
    pub(crate) fn launch_card(&self, cx: &mut Context<Self>, paused: bool) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(14.))
            .flex_1()
            .min_w(px(0.))
            .child(self.greeting_card())
            .child(fade_in("enter-news", 40, div().w_full().child(self.news_banner(cx))))
            .child(self.info_row(cx))
            .child(fade_in("enter-play", 120, div().w_full().child(self.play_button(cx, paused))))
    }

    /// `.hero__card`: padding 16×20, glass, radius 16, h2 25px/800.
    pub(crate) fn greeting_card(&self) -> impl IntoElement {
        let greeting = match &self.state.link {
            LinkStatus::Up if self.profile.authenticated => (
                "Всё готово к приключению",
                "Нажми «Играть» — мы всё подготовим сами и запустим игру \
                 под твоим именем. Ничего настраивать не нужно.",
            ),
            LinkStatus::Up if self.state.session.is_some() => (
                "Вход не выполнен",
                "Войдите в аккаунт в другом клиенте Stardust: сессия хранится в ядре и общая для обоих.",
            ),
            LinkStatus::Down(_) => ("Нет связи с ядром", "Данные появятся, когда ядро запустится."),
            _ => ("Подключение…", "Спрашиваем ядро Stardust."),
        };
        fade_in(
            "enter-greeting",
            0,
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .px(px(20.))
                .py(px(16.))
                .overflow_hidden()
                .bg(theme::glass())
                .border_1()
                .border_color(theme::glass_border())
                .rounded(px(theme::RADIUS))
                .child(
                    div()
                        .text_size(px(25.))
                        .line_height(px(33.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(theme::text())
                        .child(greeting.0),
                )
                .child(
                    div()
                        .text_size(px(16.))
                        .line_height(px(21.))
                        .text_color(theme::muted())
                        .child(greeting.1),
                ),
        )
    }
}
