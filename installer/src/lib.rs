//! Апдейтер StarDust (схема Discord): установщик и запускалка в одном бинаре.
//!
//! Ядра внутри нет: компоненты (core/winui/gpui) качаются с
//! `star.mitsuki.cc` по подписанным манифестам. Тот же формат подписи,
//! что у ядра (`crates/update-sign`), — одна проверка на всех.

#![feature(default_field_values, nonpoison_mutex, sync_nonpoison, duration_constants,
    duration_millis_float, try_blocks, likely_unlikely, thread_sleep_until, string_replace_in_place,
    path_absolute_method, once_cell_try, iter_map_windows, sort_floats, try_with_capacity,
    postfix_match, yeet_expr, mut_ref, half_open_range_patterns_in_slices, derive_from, splat,
    contracts, field_projections, extern_types, profiling_marker_api, unsafe_fields,
    inherent_associated_types, associated_type_defaults)]
#![allow(incomplete_features, unused_features)]

pub mod gui;
pub mod install;
pub mod launch;
pub mod manifest;
pub mod progress;
pub mod state;
pub mod updater;

/// Ошибка установщика: короткий код + человеческий текст.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallError {
    pub code: &'static str,
    pub message: String,
}

impl InstallError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for InstallError {}

pub type Result<T> = std::result::Result<T, InstallError>;

/// Адрес канала: единственное место распространения нового лаунчера.
/// Манифесты компонентов лежат как `{DEFAULT_CHANNEL_URL}/<компонент>.json`.
pub const DEFAULT_CHANNEL_URL: &str = "https://star.mitsuki.cc/launcher/stable";
