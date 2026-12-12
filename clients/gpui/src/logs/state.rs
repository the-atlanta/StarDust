use super::*;

impl LogsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut levels = [true; 4];
        levels[Level::Debug.index()] = false; // как в подтверждённом варианте B: INFO включён
        Self {
            entries: Vec::new(),
            log_path: SharedString::default(),
            received: 0,
            cleared_at: 0,
            levels,
            source: SourceFilter::All,
            paused: false,
            follow: true,
            scroll: UniformListScrollHandle::new(),
            stuck_at: None,
            focus_handle: cx.focus_handle(),
            query: String::new(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            regex_on: false,
            regex_error: None,
        }
    }

    /// Индексы видимых строк после фильтров уровня/источника/поиска.
    pub fn visible_indices(&self) -> Vec<usize> {
        let matcher = self.matcher();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| self.levels[entry.level.index()] && self.source.matches(entry.source))
            .filter(|(_, entry)| match &matcher {
                Search::All => true,
                Search::Text(query) => entry
                    .plain()
                    .to_lowercase()
                    .contains(&query.to_lowercase()),
                Search::Regex(regex) => regex.is_match(&entry.plain()),
            })
            .map(|(index, _)| index)
            .collect()
    }

    pub(crate) fn matcher(&self) -> Search {
        if self.query.is_empty() {
            return Search::All;
        }
        if self.regex_on {
            match Regex::new(&self.query) {
                Ok(regex) => Search::Regex(regex),
                // Битый regex: показываем все строки + inline-ошибку, не пустой список.
                Err(_) => Search::All,
            }
        } else {
            Search::Text(self.query.clone())
        }
    }

    /// Перекомпилировать поиск (вызывается при вводе и переключении Regex).
    pub(crate) fn refresh_search(&mut self) {
        self.regex_error = if self.regex_on && !self.query.is_empty() {
            Regex::new(&self.query)
                .err()
                .map(|error| SharedString::from(error.to_string()))
        } else {
            None
        };
    }

    /// Прокрутка вверх отпускает хвост, возврат в самый низ - цепляет.
    pub(crate) fn on_wheel(&mut self, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (offset, max) = {
            let state = self.scroll.0.borrow();
            (f32::from(state.base_handle.offset().y), f32::from(state.base_handle.max_offset().height))
        };
        let delta = f32::from(event.delta.pixel_delta(px(ROW_HEIGHT)).y);
        let follow = follow_after_wheel(self.follow, delta, offset, max);
        if follow != self.follow {
            self.follow = follow;
            self.stuck_at = None;
            cx.notify();
        }
    }

    pub(crate) fn toggle_level(&mut self, index: usize) {
        self.levels[index] = !self.levels[index];
    }

    pub(crate) fn copy_visible(&self, cx: &mut Context<Self>) {
        let text = self
            .visible_indices()
            .iter()
            .map(|&index| self.entries[index].plain())
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    pub(crate) fn show_in_folder(&self) {
        let path = self.log_path.clone();
        let expanded = if let Some(rest) = path.strip_prefix("~/") {
            std::env::var_os("HOME")
                .map(|home| std::path::PathBuf::from(home).join(rest))
                .unwrap_or_else(|| std::path::PathBuf::from(rest))
        } else {
            std::path::PathBuf::from(path.as_ref())
        };
        let _ = expanded;
        if crate::env_gate::var("STARDUST_GPUI_FIXTURE").is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open").arg(&expanded).spawn();
        }
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("explorer").arg(&expanded).spawn();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = std::process::Command::new("xdg-open").arg(&expanded).spawn();
        }
    }

    // ── Текстовый ввод (адаптировано из examples/input.rs GPUI) ────
}

/// `delta` > 0 - колесо вверх; `offset` отрицателен при прокрутке вниз.
pub(crate) fn follow_after_wheel(follow: bool, delta: f32, offset: f32, max: f32) -> bool {
    if delta > 0. {
        max <= 0.
    } else if delta < 0. && max + offset <= ROW_HEIGHT {
        true
    } else {
        follow
    }
}
