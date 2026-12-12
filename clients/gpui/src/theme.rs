//! Токены старого дизайна Stardust.
//!
//! Источник значений - `old_source/launcher/src/styles.css`. Держим их
//! функциями, чтобы экраны не хардкодили hex-значения и не расходились
//! с дизайн-системой.

// Полный набор токенов полезен даже там, где текущий экран их не использует:
// это справка для следующих экранов и клиентов.
#![allow(dead_code)]

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use gpui::{hsla, point, px, rgb, rgba, BoxShadow, Hsla, Rgba};

// ── Выбранные тема и акцент (Настройки ▸ Интерфейс) ─────────────────
static THEME: AtomicUsize = AtomicUsize::new(0);
static ACCENT: AtomicUsize = AtomicUsize::new(0);
pub const DEFAULT_CUSTOM: u32 = 0x7c5cff;
static CUSTOM: AtomicU32 = AtomicU32::new(DEFAULT_CUSTOM);

/// Свой акцент (#RRGGBB), когда выбран акцент 2.
pub fn set_custom(hex: u32) {
    CUSTOM.store(hex & 0xffffff, Ordering::Relaxed);
}

pub fn custom_hex() -> u32 {
    CUSTOM.load(Ordering::Relaxed)
}

/// Текст на своём акценте: `textOnAccent` из `accent.ts` (порог яркости 0.4).
fn on_accent(hex: u32) -> u32 {
    let c = [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255].map(|v| v as f32);
    let lin = |v: f32| { let c = v / 255.; if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
    let lum = 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
    let mix = |v: f32| -> u32 {
        (if lum > 0.4 { v * 0.15 } else { 255. * 0.88 + v * 0.12 }).round().clamp(0., 255.) as u32
    };
    mix(c[0]) << 16 | mix(c[1]) << 8 | mix(c[2])
}

/// 0 - классическая / фиолетовый; 1 - AMOLED / золотой; акцент 2 - свой.
pub fn set_appearance(theme: usize, accent: usize) {
    THEME.store(theme, Ordering::Relaxed);
    ACCENT.store(accent, Ordering::Relaxed);
}

pub fn appearance() -> (usize, usize) {
    (THEME.load(Ordering::Relaxed), ACCENT.load(Ordering::Relaxed))
}

fn pick(classic: Rgba, amoled: Rgba) -> Rgba {
    if appearance().0 == 1 { amoled } else { classic }
}

fn by_accent(violet: u32, gold: u32, custom: u32) -> Rgba {
    rgb(match appearance().1 {
        1 => gold,
        2 => custom,
        _ => violet,
    })
}

static PIXEL_FONT_READY: AtomicUsize = AtomicUsize::new(0);

pub fn pixel_font_loaded() {
    PIXEL_FONT_READY.store(1, Ordering::Relaxed);
}

/// GPUI запоминает неудачный поиск семейства, поэтому до регистрации
/// шрифта его имя не запрашивается.
pub fn pixel_font() -> &'static str {
    if PIXEL_FONT_READY.load(Ordering::Relaxed) == 1 { "Minecraft" } else { ".SystemUIFont" }
}

// ── Фон и поверхности ───────────────────────────────────────────────
pub fn bg() -> Rgba {
    pick(rgb(0x0a0c16), rgb(0x0c0c0c))
}

pub fn bg_deep() -> Rgba {
    pick(rgb(0x060810), rgb(0x000000))
}

pub fn bg_elevated() -> Rgba {
    pick(rgb(0x121524), rgb(0x121212))
}

pub fn surface() -> Rgba {
    pick(rgb(0x181c30), rgb(0x161616))
}

pub fn surface_hover() -> Rgba {
    pick(rgb(0x1e233a), rgb(0x1c1c1c))
}

pub fn surface_active() -> Rgba {
    pick(rgb(0x262b44), rgb(0x242424))
}

/// Стекло карточек: rgba(24, 28, 48, 0.55).
pub fn glass() -> Rgba {
    pick(rgba(0x181c308c), rgba(0x12121299))
}

/// Плотное стекло: rgba(30, 35, 58, 0.72).
pub fn glass_strong() -> Rgba {
    pick(rgba(0x1e233ab8), rgba(0x181818c7))
}

/// Рамка стекла: rgba(75, 82, 114, 0.45).
pub fn glass_border() -> Rgba {
    pick(rgba(0x4b527273), rgba(0x78787859))
}

/// Усиленная рамка стекла: rgba(92, 102, 136, 0.6).
pub fn glass_border_strong() -> Rgba {
    pick(rgba(0x5c668899), rgba(0x96969680))
}

/// Верх «ауроры» - градиент неба за контентом.
pub fn aurora_top() -> Rgba {
    pick(rgb(0x161a34), rgb(0x101010))
}

/// Полупрозрачный фон шапки: rgba(10, 11, 20, 0.4).
pub fn header_bg() -> Rgba {
    rgba(0x0a0b1466)
}

/// Затемнение полосы заголовка macOS: rgba(6, 8, 16, 0.8).
pub fn titlebar_bg() -> Rgba {
    rgba(0x060810cc)
}

// ── Текст ───────────────────────────────────────────────────────────
pub fn text() -> Rgba {
    pick(rgb(0xeceef6), rgb(0xe8e8e8))
}

pub fn muted() -> Rgba {
    pick(rgb(0x8a90ab), rgb(0x8f8f8f))
}

pub fn dim() -> Rgba {
    pick(rgb(0x6a7090), rgb(0x6b6b6b))
}

/// Тёмный текст на «золотом» (акцентном) фоне.
pub fn text_on_gold() -> Rgba {
    by_accent(0x191226, 0x1a1812, on_accent(custom_hex()))
}

// ── Акценты ─────────────────────────────────────────────────────────
pub fn accent() -> Rgba {
    by_accent(0xc9b8ff, 0xffe7a3, custom_hex())
}

pub fn accent_2() -> Rgba {
    by_accent(0xa78bfa, 0xffd66b, custom_hex())
}

/// В этой теме «золото» совпадает с фиолетовым акцентом.
pub fn gold() -> Rgba {
    by_accent(0xc9b8ff, 0xffe7a3, custom_hex())
}

pub fn danger() -> Rgba {
    rgb(0xff7a8a)
}

pub fn play() -> Rgba {
    rgb(0x7ee0b0)
}

pub fn play_2() -> Rgba {
    rgb(0x5cb8a8)
}

pub fn sky() -> Rgba {
    rgb(0x8ab4f8)
}

pub fn emerald() -> Rgba {
    rgb(0x7ee0b0)
}

pub fn amber() -> Rgba {
    rgb(0xf59e0b)
}

// ── Градиент кнопки Play ────────────────────────────────────────────
// Внимание: `.btn--play` в CSS использует свои цвета, а не токен
// `--play-grad`: rgba(52,211,153,.95) → rgba(16,185,129,.95).
pub fn play_btn_from() -> Rgba {
    rgba(0x34d399f2)
}

pub fn play_btn_to() -> Rgba {
    rgba(0x10b981f2)
}

pub fn play_btn_hover_from() -> Rgba {
    rgb(0x4ade80)
}

pub fn play_btn_hover_to() -> Rgba {
    rgb(0x10b981)
}

// ── Радиусы ─────────────────────────────────────────────────────────
/// Карточки и модалки.
pub const RADIUS: f32 = 16.;
/// Кнопки и поля ввода.
pub const RADIUS_SM: f32 = 11.;

// ── Цветовые утилиты ────────────────────────────────────────────────
/// Цвет текста с заданной прозрачностью (CSS `opacity` у текста).
pub fn text_alpha(factor: f32) -> Hsla {
    Hsla::from(text()).opacity(factor)
}

pub fn white_alpha(alpha: f32) -> Hsla {
    hsla(0., 0., 1., alpha)
}

pub fn black_alpha(alpha: f32) -> Hsla {
    hsla(0., 0., 0., alpha)
}

pub fn accent_alpha(alpha: f32) -> Hsla {
    Hsla::from(accent()).opacity(alpha)
}

pub fn amber_alpha(alpha: f32) -> Hsla {
    Hsla::from(amber()).opacity(alpha)
}

pub fn play_alpha(alpha: f32) -> Hsla {
    Hsla::from(play()).opacity(alpha)
}

pub fn emerald_alpha(alpha: f32) -> Hsla {
    Hsla::from(emerald()).opacity(alpha)
}

// ── Тени ────────────────────────────────────────────────────────────
/// Тень карточек: `0 20px 60px -20px rgba(0, 0, 0, .7)`.
pub fn shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: black_alpha(0.7),
        offset: point(px(0.), px(20.)),
        blur_radius: px(60.),
        spread_radius: px(-20.),
    }]
}

/// Свечение акцента:
/// `0 0 0 1px glass-border-strong, 0 10px 40px -12px rgba(201, 184, 255, .35)`.
pub fn glow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: Hsla::from(glass_border_strong()),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
        },
        glow_shadow(accent_alpha(0.35), 10., 40., -12.),
    ]
}

/// Одна цветная тень-свечение: точки «новое», аватар, кнопка Play, площадка.
pub fn glow_shadow(color: Hsla, offset_y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(offset_y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
    }
}

/// Ближайший аналог `outline: 2px solid var(--accent); outline-offset: 2px`:
/// в GPUI 0.2.2 нет CSS-outline, рисуем 2px кольцо тенью.
pub fn focus_ring() -> BoxShadow {
    BoxShadow {
        color: Hsla::from(accent()),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
    }
}

/// Рамка икон-кнопки при наведении: rgba(255, 159, 67, 0.4).
pub fn icon_hover_border() -> Hsla {
    Hsla::from(rgba(0xff9f4366))
}
