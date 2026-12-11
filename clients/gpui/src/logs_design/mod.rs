//! Дизайн экрана логов Stardust (GPUI) — ПРЕВЬЮ, НЕ ПРОД.
//!
//! Файл самодостаточен (зависит только от `gpui` и `std`), чтобы его мог
//! подключить отдельный превью-бинарник `src/bin/logs_preview.rs`. Когда
//! главный агент встроит экран в настройки, цвета-дубли ниже заменяются на
//! `crate::theme`.
//!
//! Три варианта переключаются аргументом/env превью-бинарника
//! (`LOGS_DESIGN_VARIANT=A|B|C`, `--variant B`):
//!
//! - **A «Console»** — ближе всего к macOS Console: сайдбар источников и
//!   фильтров слева, таблица Тype/Time/Level/Message, пресеты
//!   «Все сообщения / Ошибки и сбои», панель деталей выбранной строки снизу.
//! - **B «Flow Lock»** — плотный терминальный лог на всю ширину: моноширинные
//!   строки 19px, нижний тулбар как в Flow Lock Game Log (Пауза — аналог
//!   Stop Boot, Follow, путь к latest.log, Copy, Show in Finder).
//! - **C «Stardust Glass»** — родной стеклянный стиль лаунчера: лог внутри
//!   glass-карточки с заголовком «Логи», пилюли-чипсы, тонкая полоса деталей.
//!
//! Все варианты разделяют: чипы уровней DEBUG/INFO/WARN/ERROR, источник
//! All/Game/Launcher (Все/Игра/Лаунчер), поиск + чекбокс Regex, Follow,
//! Пауза/Очистка, внизу путь к файлу + Copy + Show in Finder/Explorer
//! (подпись платформенная через `cfg!`, раскладка одна).
//!
//! ОГРАНИЧЕНИЯ ПРЕВЬЮ (не прод):
//! - Данные — правдоподобный мок (`MOCK_ENTRIES`), реального tail-а нет.
//! - Regex — мини-движок ниже (`. * + ? ^ $ | [...] \d\w\s`, без групп) вместо
//!   крейта `regex`; в проде подключать настоящий.
//! - Поиск вводится через `on_key_down` (без IME/маркеров текста GPUI);
//!   прод-вариант — полноценный `EntityInputHandler` как в examples/input.rs.
//! - Follow в превью показывает срез списка (хвост/голова), а не
//!   `ScrollHandle::scroll_to_bottom` — в проде нужен скролл-хендл.

#![allow(dead_code)]

use gpui::{
    div, linear_color_stop, linear_gradient, px, rgb, rgba, ClipboardItem, Context, FocusHandle,
    FontWeight, Hsla, KeyDownEvent, MouseButton, Render, Rgba, SharedString, Window,
};
use gpui::prelude::*;


// ── Цвета: дубли токенов theme.rs (при интеграции → crate::theme) ───
fn c_bg_deep() -> Rgba { rgb(0x060810) }
fn c_surface() -> Rgba { rgb(0x181c30) }
fn c_surface_active() -> Rgba { rgb(0x262b44) }
fn c_glass() -> Rgba { rgba(0x181c308c) }
fn c_glass_border() -> Rgba { rgba(0x4b527273) }
fn c_text() -> Rgba { rgb(0xeceef6) }
fn c_muted() -> Rgba { rgb(0x8a90ab) }
fn c_dim() -> Rgba { rgb(0x6a7090) }
fn c_accent() -> Rgba { rgb(0xc9b8ff) }
fn c_aurora_top() -> Rgba { rgb(0x161a34) }
fn c_console_blue() -> Rgba { rgb(0x0a84ff) }

fn text_alpha(f: f32) -> Hsla { Hsla::from(c_text()).opacity(f) }
fn white_alpha(f: f32) -> Hsla { gpui::hsla(0., 0., 1., f) }
fn accent_alpha(f: f32) -> Hsla { Hsla::from(c_accent()).opacity(f) }

// ── Вариант, источник, уровень ──────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Console,
    Flow,
    Glass,
}

impl Variant {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "a" | "console" => Some(Self::Console),
            "b" | "flow" => Some(Self::Flow),
            "c" | "glass" => Some(Self::Glass),
            _ => None,
        }
    }
    pub fn letter(self) -> &'static str {
        match self {
            Self::Console => "A",
            Self::Flow => "B",
            Self::Glass => "C",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Console => "вариант A · Console",
            Self::Flow => "вариант B · Flow Lock",
            Self::Glass => "вариант C · Stardust Glass",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SourceFilter {
    All,
    Game,
    Launcher,
}

impl SourceFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Все",
            Self::Game => "Игра",
            Self::Launcher => "Лаунчер",
        }
    }
    pub fn label_en(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Game => "Game",
            Self::Launcher => "Launcher",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SourceKind {
    Game,
    Launcher,
}

impl SourceKind {
    pub fn filter(self) -> SourceFilter {
        match self {
            Self::Game => SourceFilter::Game,
            Self::Launcher => SourceFilter::Launcher,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Game => "Игра",
            Self::Launcher => "Лаунчер",
        }
    }
    pub fn label_en(self) -> &'static str {
        match self {
            Self::Game => "GAME",
            Self::Launcher => "LNCH",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Debug, Level::Info, Level::Warn, Level::Error];
    pub fn label(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
    pub fn index(self) -> usize {
        match self {
            Self::Debug => 0,
            Self::Info => 1,
            Self::Warn => 2,
            Self::Error => 3,
        }
    }
    pub fn color(self) -> Rgba {
        match self {
            Self::Debug => rgb(0x6a7090),
            Self::Info => rgb(0x8ab4f8),
            Self::Warn => rgb(0xf5b945),
            Self::Error => rgb(0xff7a8a),
        }
    }
}

// ── Мок-данные (ТОЛЬКО превью, не прод) ─────────────────────────────

#[derive(Clone, Copy, Debug)]
pub struct LogEntry {
    pub time: &'static str,
    pub source: SourceKind,
    pub level: Level,
    pub thread: &'static str,
    pub origin: &'static str,
    pub message: &'static str,
}

use Level as L;
use SourceKind as S;

pub struct LogsView {
    variant: Variant,
    source: SourceFilter,
    levels: [bool; 4],
    query: String,
    regex: bool,
    follow: bool,
    paused: bool,
    cleared: bool,
    selected: Option<usize>,
    copied: bool,
    focus_search: FocusHandle,
}

#[derive(Clone, Copy)]
enum GhostAction {
    Pause,
    Clear,
    Copy,
    Show,
}

pub(crate) mod mock;
pub(crate) mod regex;
pub(crate) mod view_state;
pub(crate) mod common;
pub(crate) mod variant_a;
pub(crate) mod variant_a_table;
pub(crate) mod variant_a_bottom;
pub(crate) mod variant_b;
pub(crate) mod variant_b_rows;
pub(crate) mod variant_c;
pub(crate) mod variant_c_glass;
pub(crate) mod render;
#[cfg(test)]
mod tests;
pub(crate) use mock::*;
pub(crate) use regex::*;
