use super::*;

impl Profile {
    pub fn from_core(state: &CoreState) -> Self {
        let user = state.user();
        let username = match (&state.link, user) {
            (_, Some(user)) => user.username.clone(),
            (LinkStatus::Up, None) if state.session.is_some() => "Вход не выполнен".to_string(),
            (LinkStatus::Down(_), None) => "Нет связи с ядром".to_string(),
            _ => "Подключение…".to_string(),
        };
        let manifest = state.manifest.as_ref();
        let minecraft = manifest.map(|m| m.mc_version.clone()).unwrap_or_default();
        let loader_kind = manifest.map(|m| m.loader.clone()).unwrap_or_default();
        let mut warnings = Vec::new();
        if let LinkStatus::Down(reason) = &state.link {
            warnings.push(reason.clone());
        }
        if user.is_some_and(|u| u.banned) {
            warnings.push("Аккаунт заблокирован".to_string());
        }
        if let Some(error) = &state.manifest_error {
            warnings.push(format!("Сборка не получена: {error}"));
        }
        if manifest.is_some_and(|m| m.offline) {
            warnings.push("Список сборки из кеша: сервер не отвечает".to_string());
        }
        if let Some(error) = &state.action_error {
            warnings.push(format!("Ошибка: {error}"));
        }
        if let Some(error) = &state.game.error {
            warnings.push(format!("Запуск: {error}"));
        }
        warnings.extend(state.game.warnings.iter().cloned());
        Self {
            username,
            short_id: user.map(|u| short_id(&u.profile_id)).unwrap_or_else(|| DASH.into()),
            authenticated: user.is_some(),
            playtime_label: state.account.playtime_secs.or(state.playtime_seconds).map(format_playtime).unwrap_or_else(|| DASH.into()),
            last_join_label: state
                .account
                .last_joined_at
                .as_deref()
                .and_then(crate::home::news::local_date)
                .map_or_else(|| DASH.into(), |t| format!("{:02}.{:02} {:02}:{:02}", t.tm_mday, t.tm_mon + 1, t.tm_hour, t.tm_min)),
            build_caption: if manifest.is_some() {
                build_caption(&minecraft, &loader_kind, "")
            } else {
                DASH.into()
            },
            minecraft,
            loader_kind,
            total_mods: state.mods.as_ref().map(Vec::len),
            enabled_mods: state.mods.iter().flatten().filter(|m| m.enabled).count(),
            server: state.server.clone(),
            warnings,
        }
    }

    /// `.hero__stat-value--online/offline` для карточки сервера.
    pub fn server_status(&self) -> &'static str {
        match self.server.online {
            Some(true) => "Онлайн",
            Some(false) => "Офлайн",
            None => DASH,
        }
    }
}

/// `a9de8c42…81cf`.
pub(crate) fn short_id(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    if chars.len() <= 14 {
        return id.to_string();
    }
    let head: String = chars[..8].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}
