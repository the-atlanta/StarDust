//! Логи: продакшн-интеграция варианта B «Flow Lock».
//!
//! Источник данных - живой `LogService` ядра (см. live.rs и core_link).
//!
//! Ввод поиска - настоящий: `EntityInputHandler` (как в примере `input` из GPUI),
//! курсор/выделение, вставка из буфера. Фильтрация - настоящий крейт `regex`.
//! Список строк виртуализирован `uniform_list`, Follow - `scroll_to_item`.

use std::ops::Range;

use gpui::{
    div, prelude::*, px, rgb, ClipboardItem, Context, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, ScrollWheelEvent, FocusHandle, Focusable, FontWeight, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Render, ScrollStrategy, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle,
    UniformListScrollHandle, Window, uniform_list,
};
use regex::Regex;

use crate::theme;

// ── Модель данных (строки приходят из LogService ядра) ─────────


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

    pub fn color(self) -> Hsla {
        match self {
            Self::Debug => Hsla::from(theme::dim()),
            Self::Info => Hsla::from(theme::sky()),
            Self::Warn => Hsla::from(theme::amber()),
            Self::Error => Hsla::from(theme::danger()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LogSource {
    Game,
    Launcher,
}

impl LogSource {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Game => "GAME",
            Self::Launcher => "LNCH",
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
            Self::All => "ALL",
            Self::Game => "GAME",
            Self::Launcher => "LAUNCHER",
        }
    }

    fn matches(self, source: LogSource) -> bool {
        match self {
            Self::All => true,
            Self::Game => source == LogSource::Game,
            Self::Launcher => source == LogSource::Launcher,
        }
    }
}

/// Одна строка лога. Строки owned, чтобы реальные данные ядра встали без правок.
#[derive(Clone, Debug)]
pub struct LogEntry {
    pub time: SharedString,
    pub level: Level,
    pub source: LogSource,
    pub module: SharedString,
    pub message: SharedString,
}

impl LogEntry {
    /// Плоская строка для поиска и копирования.
    pub fn plain(&self) -> String {
        format!(
            "{} {:<5} {} [{}] {}",
            self.time,
            self.level.label(),
            self.source.tag(),
            self.module,
            self.message
        )
    }
}

// ── Платформенный моноширинный шрифт ───────────────────────────────

pub fn mono_font() -> &'static str {
    if cfg!(target_os = "windows") {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        crate::platform::MONO
    } else {
        "monospace"
    }
}

/// Подпись кнопки открытия папки: платформенная, раскладка одна.
pub fn show_in_label() -> &'static str {
    if cfg!(target_os = "windows") {
        "Show in Explorer"
    } else if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Open folder"
    }
}

// ── Вью логов ─────────────────────────────────────────────────────

const ROW_HEIGHT: f32 = 20.;
const FONT_SIZE: f32 = 11.5;

pub struct LogsView {
    entries: Vec<LogEntry>,
    log_path: SharedString,
    /// Строк принято всего и сколько из них скрыто «Очистить».
    received: u64,
    cleared_at: u64,
    levels: [bool; 4],
    source: SourceFilter,
    paused: bool,
    follow: bool,
    scroll: UniformListScrollHandle,
    /// (видимых строк, принято всего) на момент последней прокрутки к хвосту.
    stuck_at: Option<(usize, u64)>,

    // Поиск: настоящий текстовый ввод.
    focus_handle: FocusHandle,
    query: String,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<gpui::ShapedLine>,
    last_bounds: Option<gpui::Bounds<Pixels>>,
    is_selecting: bool,
    regex_on: bool,
    regex_error: Option<SharedString>,
}

pub(crate) mod state;
pub(crate) mod search_input;
pub(crate) mod ime;
pub(crate) mod toolbar;
pub(crate) mod rows;
pub(crate) mod render;
pub(crate) mod search_text;
#[cfg(test)]
pub(crate) mod mock;
#[cfg(test)]
mod tests;
pub(crate) mod live;
pub(crate) use ime::*;
pub(crate) use render::*;
pub(crate) use search_text::*;
#[cfg(test)]
pub(crate) use mock::*;
