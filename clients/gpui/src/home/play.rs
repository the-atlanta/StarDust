//! Кнопка Play: вид и действие выводятся из состояния ядра.

use crate::core_link::{Command, CoreState, LinkStatus};

/// Что показывать в нижней полоске прогресса.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum PlayPhase {
    Hidden,
    /// Доля неизвестна - бегущая полоска.
    Indeterminate,
    Determinate(f32),
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct PlayView {
    pub title: &'static str,
    /// Подпись этапа - `progress.label` из оригинала.
    pub stage: String,
    pub percent: String,
    pub phase: PlayPhase,
    /// `None` - нажимать нечего.
    pub action: Option<Command>,
}

fn idle(title: &'static str, action: Option<Command>) -> PlayView {
    PlayView { title, stage: String::new(), percent: String::new(), phase: PlayPhase::Hidden, action }
}

fn busy(title: &'static str, stage: &str, fraction: f32, action: Option<Command>) -> PlayView {
    let known = fraction > 0. && fraction <= 1.;
    PlayView {
        title,
        stage: stage.to_string(),
        percent: if known { format!("{:.0}%", fraction * 100.) } else { "…".into() },
        phase: if known { PlayPhase::Determinate(fraction) } else { PlayPhase::Indeterminate },
        action,
    }
}

impl PlayView {
    pub(crate) fn from_core(state: &CoreState) -> Self {
        match &state.link {
            LinkStatus::Connecting => return idle("Подключение…", None),
            LinkStatus::Down(_) => return idle("Нет связи с ядром", None),
            LinkStatus::Up => {}
        }
        if let Some(sync) = &state.sync {
            return busy("Установка…", &sync.phase, sync.fraction, None);
        }
        let game = &state.game;
        if game.active() {
            let cancel = game.operation_id.is_some().then_some(Command::Stop);
            return match game.state.as_str() {
                "running" => idle("Остановить игру", cancel),
                _ => busy("Запуск…", &game.phase, game.progress, cancel),
            };
        }
        if state.user().is_none() {
            return idle("Вход не выполнен", None);
        }
        match &state.mods {
            None => idle("Сборка неизвестна", None),
            Some(_) if state.installed() => idle("Играть", Some(Command::Play)),
            Some(_) => idle("Установить", Some(Command::Play)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_link::{Game, Mod, Session};

    #[test]
    fn button_follows_core_state() {
        let mut state = CoreState::default();
        assert_eq!(PlayView::from_core(&state).action, None);
        state.link = LinkStatus::Up;
        assert_eq!(PlayView::from_core(&state).title, "Вход не выполнен");
        state.session = Some(Session { authenticated: true, ..Session::default() });
        state.mods = Some(vec![Mod { id: "a".into(), name: "a".into(), enabled: true, present: false, optional: false, version: String::new(), path: "mods/a.jar".into(), description: String::new(), size_bytes: None }]);
        assert_eq!(PlayView::from_core(&state).title, "Установить");
        state.mods.as_mut().unwrap()[0].present = true;
        assert_eq!(PlayView::from_core(&state).action, Some(Command::Play));
        state.game = Game { state: "running".into(), operation_id: Some("op".into()), ..Game::default() };
        assert_eq!(PlayView::from_core(&state).action, Some(Command::Stop));
    }
}
