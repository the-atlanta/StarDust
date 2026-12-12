use super::*;

/// Файл конфига приложения (Developer mode и т.п.), рядом с кешем скинов.
pub(crate) fn app_config_path() -> std::path::PathBuf {
    let cache_dir = crate::skin::cache_dir();
    cache_dir
        .parent()
        .map(|parent| parent.join("gpui-settings.json"))
        .unwrap_or_else(|| cache_dir.join("gpui-settings.json"))
}

pub(crate) fn load_developer_mode() -> bool {
    std::fs::read_to_string(app_config_path())
        .map(|json| crate::env_gate::parse_developer_mode(&json))
        .unwrap_or(false)
}

pub(crate) fn save_developer_mode(enabled: bool) {
    let path = app_config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, crate::env_gate::developer_mode_config_json(enabled));
}

/// Пауза анимаций в простое: 3с как в оригинале; для замеров кадра можно
/// увеличить через `STARDUST_GPUI_IDLE_SECS`.
pub(crate) fn idle_timeout() -> Duration {
    crate::env_gate::var("STARDUST_GPUI_IDLE_SECS")
        .and_then(|value| value.parse::<f32>().ok())
        .map(|seconds| Duration::from_secs_f32(seconds.max(0.)))
        .unwrap_or(Duration::from_secs(3))
}

// ── Мелкие строители ─────────────────────────────────────────────

pub(crate) fn card_title(title: &'static str) -> impl IntoElement {
    div()
        .text_size(px(10.))
        .line_height(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme::text_alpha(0.4))
        .mb(px(2.))
        .child(title)
}

pub(crate) fn stat_value(value: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_size(px(20.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .line_height(px(22.))
        .text_color(theme::text())
        .child(value.into())
}

/// `.hero__stat-value--online`: «Онлайн» зелёным.
pub(crate) fn status_value(value: &'static str, online: Option<bool>) -> impl IntoElement {
    div()
        .text_size(px(20.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .line_height(px(22.))
        .text_color(if online == Some(true) { theme::emerald() } else { theme::text() })
        .child(value)
}

pub(crate) fn stat_label(label: &'static str) -> impl IntoElement {
    div()
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(theme::text_alpha(0.5))
        .child(label)
}

pub(crate) fn stat_block(value: impl Into<SharedString>, label: &'static str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(stat_value(value))
        .child(stat_label(label))
}

/// Каскадное появление `.stagger-item` + `fadeUp`:
/// opacity 0 → 1, 500ms, cubic-bezier(0.22, 1, 0.36, 1), задержка по индексу.
/// GPUI не умеет `animation-delay`, поэтому задержка «запечена» в длительность
/// и в пересчёт локального прогресса.
pub(crate) fn fade_in<E: IntoElement + Styled + 'static>(
    id: &'static str,
    delay_ms: u64,
    el: E,
) -> impl IntoElement {
    // Короткий каскад: воспринимаемый запуск не должен ждать ~0.8с.
    let total = 180 + delay_ms;
    let delay = delay_ms as f32 / total as f32;
    el.with_animation(
        id,
        // В сравнении с оригиналом появление мгновенное: снимок не должен
        // попадать в середину проявления.
        Animation::new(Duration::from_millis(if super::fixture::enabled() { 1 } else { total })),
        move |el, delta| {
            let local = ((delta - delay) / (1. - delay)).clamp(0., 1.);
            el.opacity(ease_out_quint()(local))
        },
    )
}

// ── Блик и прогресс кнопки Play ──────────────────────────────────

/// `.btn--play::after` + `sheen 3.5s ease-in-out infinite`:
/// 0%,60% → left -60%; 100% → left 130%. Два пути на кадр - дёшево.
pub(crate) fn sheen(paused: bool) -> impl IntoElement {
    if paused {
        // В покое блик стоит на 0% (left: -60%) - за пределами кнопки.
        return div().into_any_element();
    }
    canvas(|_, _, _| (), |bounds, _, window, _| paint_sheen(bounds, window, 0.))
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .w_full()
        .h_full()
        .with_animation(
            "play-sheen",
            Animation::new(Duration::from_millis(3500)).repeat(),
            |_, delta| {
                let t = if delta < 0.6 {
                    0.
                } else {
                    (delta - 0.6) / 0.4
                };
                let eased = ease_in_out(t);
                canvas(|_, _, _| (), move |bounds, _, window, _| {
                    paint_sheen(bounds, window, eased)
                })
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .w_full()
                .h_full()
            },
        )
        .into_any_element()
}

pub(crate) fn paint_sheen(bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window, t: f32) {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let stripe = w * 0.34;
    let x = w * (-0.6 + 1.9 * t);
    // skewX(-20deg): низ полосы смещён влево на tan(20°)·h.
    let skew = h * 0.364;
    let mid = x + stripe / 2.;

    paint_sheen_band(window, bounds, x, mid, skew, false);
    paint_sheen_band(window, bounds, mid, x + stripe, skew, true);
}

pub(crate) fn paint_sheen_band(
    window: &mut Window,
    bounds: gpui::Bounds<gpui::Pixels>,
    x0: f32,
    x1: f32,
    skew: f32,
    second_half: bool,
) {
    let h = bounds.size.height;
    let mut builder = gpui::PathBuilder::fill();
    builder.move_to(point(bounds.origin.x + px(x0), bounds.origin.y));
    builder.line_to(point(bounds.origin.x + px(x1), bounds.origin.y));
    builder.line_to(point(bounds.origin.x + px(x1 - skew), bounds.origin.y + h));
    builder.line_to(point(bounds.origin.x + px(x0 - skew), bounds.origin.y + h));
    builder.close();
    if let Ok(path) = builder.build() {
        // linear-gradient(100deg, transparent, rgba(255,255,255,.18), transparent)
        // из двух стопов на половину полосы каждый.
        let (from, to) = if second_half {
            (theme::white_alpha(0.18), theme::white_alpha(0.0))
        } else {
            (theme::white_alpha(0.0), theme::white_alpha(0.18))
        };
        window.paint_path(
            path,
            linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)),
        );
    }
}

/// Нижняя полоска 5px: `.play-button__track` + `.play-button__bar`.
pub(crate) fn progress_track(phase: PlayPhase) -> impl IntoElement {
    let bar = match phase {
        PlayPhase::Hidden => div().h_full().w(px(0.)).into_any_element(),
        PlayPhase::Determinate(fraction) => div()
            .h_full()
            .w(relative(fraction))
            .bg(theme::white_alpha(0.7))
            .shadow(vec![theme::glow_shadow(theme::white_alpha(0.6), 0., 18., 0.)])
            .into_any_element(),
        PlayPhase::Indeterminate => div()
            .h_full()
            .w(relative(0.35))
            .bg(theme::white_alpha(0.7))
            .shadow(vec![theme::glow_shadow(theme::white_alpha(0.6), 0., 18., 0.)])
            .with_animation(
                "play-indeterminate",
                Animation::new(Duration::from_millis(1200)).repeat(),
                |el, delta| el.ml(relative(-0.35 + 1.35 * ease_in_out(delta))),
            )
            .into_any_element(),
    };

    div()
        .absolute()
        .bottom(px(0.))
        .left(px(0.))
        .w_full()
        .h(px(5.))
        .bg(theme::black_alpha(0.2))
        .overflow_hidden()
        .child(bar)
}
