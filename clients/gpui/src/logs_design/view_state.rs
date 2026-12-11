use super::*;

impl LogsView {
    pub fn new(cx: &mut Context<Self>, variant: Variant) -> Self {
        let first_of = |lvl: Level| MOCK_ENTRIES.iter().position(|e| e.level == lvl);
        let last_of = |lvl: Level| MOCK_ENTRIES.iter().rposition(|e| e.level == lvl);
        let (levels, selected) = match variant {
            Variant::Console => ([true, true, true, true], first_of(Level::Error)),
            Variant::Flow => ([true, true, true, true], None),
            Variant::Glass => ([false, true, true, true], last_of(Level::Warn)),
        };
        Self {
            variant,
            source: SourceFilter::All,
            levels,
            query: String::new(),
            regex: false,
            follow: true,
            paused: false,
            cleared: false,
            selected,
            copied: false,
            focus_search: cx.focus_handle(),
        }
    }

    pub(crate) fn visible_indices(&self) -> Vec<usize> {
        if self.cleared {
            return Vec::new();
        }
        MOCK_ENTRIES
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                (self.source == SourceFilter::All || e.source.filter() == self.source)
                    && self.levels[e.level.index()]
                    && entry_matches(e, &self.query, self.regex)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub(crate) fn page(&self, all: &[usize]) -> Vec<usize> {
        let page_size = match self.variant {
            Variant::Console => 20,
            Variant::Flow => 30,
            Variant::Glass => 21,
        };
        if self.follow && !self.paused {
            let start = all.len().saturating_sub(page_size);
            all[start..].to_vec()
        } else {
            all.iter().take(page_size).copied().collect()
        }
    }

    pub(crate) fn counts(&self) -> (usize, usize, usize, [usize; 4]) {
        let mut game = 0usize;
        let mut launcher = 0usize;
        let mut lv = [0usize; 4];
        for e in MOCK_ENTRIES {
            match e.source {
                SourceKind::Game => game += 1,
                SourceKind::Launcher => launcher += 1,
            }
            lv[e.level.index()] += 1;
        }
        (game, launcher, game + launcher, lv)
    }

    pub(crate) fn on_search_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        match ks.key.as_str() {
            "backspace" => {
                self.query.pop();
            }
            "escape" => {
                self.query.clear();
            }
            _ => {
                if ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt {
                    return;
                }
                if let Some(chars) = &ks.key_char {
                    for ch in chars.chars() {
                        if !ch.is_control() {
                            self.query.push(ch);
                        }
                    }
                }
            }
        }
        self.copied = false;
        cx.notify();
    }

    pub(crate) fn copy_visible(&mut self, cx: &mut Context<Self>) {
        let idx = self.visible_indices();
        let text = idx
            .iter()
            .map(|&i| {
                let e = &MOCK_ENTRIES[i];
                format!("[{}] [{}/{}] [{}]: {}", e.time, e.thread, e.level.label(), e.origin, e.message)
            })
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        cx.notify();
    }

    // ── Общие куски ───────────────────────────────────────────────
}
