//! Данные главного экрана, выведенные из состояния ядра.
//!
//! Форматирование повторяет `MainScreen.tsx`: `formatPlaytime`,
//! `pingColor`, подпись сборки. Неизвестное значение - прочерк.

use gpui::Rgba;

use crate::core_link::{CoreState, LinkStatus, ServerInfo};

pub const DASH: &str = "—";

#[derive(Clone, Default)]
pub struct Profile {
    pub username: String,
    pub short_id: String,
    pub authenticated: bool,
    pub playtime_label: String,
    pub last_join_label: String,
    pub minecraft: String,
    pub loader_kind: String,
    pub build_caption: String,
    pub total_mods: Option<usize>,
    pub enabled_mods: usize,
    pub server: ServerInfo,
    /// Почему данные неполные и предупреждения ядра.
    pub warnings: Vec<String>,
}

pub(crate) mod format;
pub(crate) mod from_core;
pub(crate) mod labels;
#[cfg(test)]
mod tests;
pub(crate) use format::*;
pub(crate) use labels::*;
