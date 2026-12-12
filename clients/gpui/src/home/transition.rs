//! Плавное появление экрана (`glassIn`: opacity 0 -> 1) при смене экрана или раздела.

use std::time::Duration;

use gpui::{ease_out_quint, Animation, AnimationExt};

use super::*;

impl HomeView {
    pub(crate) fn screen_key(&self) -> usize {
        if self.onboarding {
            return 100;
        }
        match self.screen {
            Screen::Main => 0,
            Screen::News => 1,
            Screen::Build(tab) => 10 + tab,
            Screen::Customize(tab) => 20 + tab,
            Screen::Settings(section) => 30 + SettingsSection::ALL.iter().position(|s| *s == section).unwrap_or(0),
        }
    }

    pub(crate) fn screen_transition(key: usize, animated: bool, screen: AnyElement) -> AnyElement {
        let wrap = div().flex_1().min_h(px(0.)).flex().flex_col().child(screen);
        if !animated || super::fixture::enabled() {
            return wrap.into_any_element();
        }
        wrap.with_animation(("screen", key), Animation::new(Duration::from_millis(280)).with_easing(ease_out_quint()), |d, t| d.opacity(t))
            .into_any_element()
    }
}
