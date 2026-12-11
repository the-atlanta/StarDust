use super::*;

impl LogsView {
    pub(crate) fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    pub(crate) fn move_to(&mut self, offset: usize) {
        self.selected_range = offset..offset;
        self.marked_range = None;
    }

    pub(crate) fn select_to(&mut self, offset: usize) {
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
    }

    pub(crate) fn previous_boundary(&self, offset: usize) -> usize {
        self.query[..offset]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0)
    }

    pub(crate) fn next_boundary(&self, offset: usize) -> usize {
        self.query[offset..]
            .char_indices()
            .nth(1)
            .map(|(index, _)| offset + index)
            .unwrap_or(self.query.len())
    }

    /// Индекс в строке по координате x внутри поля поиска.
    pub(crate) fn index_for_mouse_position(&self, position: gpui::Point<Pixels>) -> usize {
        if self.query.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.query.len();
        }
        line.closest_index_for_x(position.x - bounds.left())
    }

    pub(crate) fn backspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let start = self.previous_boundary(self.cursor_offset());
            self.select_to(start);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    pub(crate) fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let end = self.next_boundary(self.cursor_offset());
            self.select_to(end);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    pub(crate) fn left(&mut self) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()));
        } else {
            self.move_to(self.selected_range.start);
        }
    }

    pub(crate) fn right(&mut self) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.cursor_offset()));
        } else {
            self.move_to(self.selected_range.end);
        }
    }

    pub(crate) fn select_all(&mut self) {
        self.selected_range = 0..self.query.len();
        self.selection_reversed = false;
    }

    pub(crate) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text.replace('\n', " "), window, cx);
        }
    }

    pub(crate) fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let platform = keystroke.modifiers.platform;
        match keystroke.key.as_str() {
            "backspace" => self.backspace(window, cx),
            "delete" => self.delete(window, cx),
            "left" => self.left(),
            "right" => self.right(),
            "home" => self.move_to(0),
            "end" => self.move_to(self.query.len()),
            "a" if platform => self.select_all(),
            "v" if platform => self.paste(window, cx),
            "c" if platform => {
                if !self.selected_range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.query[self.selected_range.clone()].to_string(),
                    ));
                }
            }
            "escape" => self.selected_range = self.query.len()..self.query.len(),
            _ => return,
        }
        self.refresh_search();
        cx.notify();
    }
}
