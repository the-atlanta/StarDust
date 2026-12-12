//! Однострочное поле ввода (.field input): набор, IME, буфер обмена,
//! маска пароля с кнопкой показа. Курсор двигается стрелками и мышью.

use std::ops::Range;

use gpui::{
    div, prelude::*, px, App, Bounds, ClipboardItem, Context, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    UTF16Selection, Window,
};

use crate::theme;

mod element;

/// Enter в поле.
pub(crate) struct Submit;

pub(crate) struct TextInput {
    pub(crate) text: String,
    placeholder: SharedString,
    password: bool,
    revealed: bool,
    selected: Range<usize>,
    marked: Option<Range<usize>>,
    focus: FocusHandle,
    pub(crate) layout: Option<(gpui::ShapedLine, Bounds<Pixels>)>,
}

impl EventEmitter<Submit> for TextInput {}

impl TextInput {
    pub fn new(placeholder: &'static str, password: bool, cx: &mut Context<Self>) -> Self {
        Self {
            text: String::new(),
            placeholder: placeholder.into(),
            password,
            revealed: false,
            selected: 0..0,
            marked: None,
            focus: cx.focus_handle().tab_stop(true),
            layout: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_string();
        self.selected = text.len()..text.len();
        self.marked = None;
        cx.notify();
    }

    fn masked(&self) -> bool {
        self.password && !self.revealed
    }

    /// Смещение в тексте -> смещение в отображаемой строке (маска «•»).
    pub(crate) fn shown_offset(&self, offset: usize) -> usize {
        if self.masked() {
            self.text[..offset].chars().count() * '•'.len_utf8()
        } else {
            offset
        }
    }

    fn real_offset(&self, shown: usize) -> usize {
        if !self.masked() {
            return shown.min(self.text.len());
        }
        let chars = shown / '•'.len_utf8();
        self.text.char_indices().nth(chars).map_or(self.text.len(), |(i, _)| i)
    }

    fn prev(&self, at: usize) -> usize {
        self.text[..at].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn next(&self, at: usize) -> usize {
        self.text[at..].chars().next().map_or(at, |c| at + c.len_utf8())
    }

    fn replace(&mut self, range: Range<usize>, new: &str, cx: &mut Context<Self>) {
        let new = new.replace(['\n', '\r'], "");
        self.text.replace_range(range.clone(), &new);
        let end = range.start + new.len();
        self.selected = end..end;
        self.marked = None;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let sel = self.selected.clone();
        let command = stroke.modifiers.platform || stroke.modifiers.control;
        match stroke.key.as_str() {
            "enter" => cx.emit(Submit),
            "tab" if stroke.modifiers.shift => window.focus_prev(),
            "tab" => window.focus_next(),
            "backspace" => {
                let from = if sel.is_empty() { self.prev(sel.start) } else { sel.start };
                self.replace(from..sel.end, "", cx);
            }
            "delete" => {
                let to = if sel.is_empty() { self.next(sel.end) } else { sel.end };
                self.replace(sel.start..to, "", cx);
            }
            "left" => self.move_to(if sel.is_empty() { self.prev(sel.start) } else { sel.start }, cx),
            "right" => self.move_to(if sel.is_empty() { self.next(sel.end) } else { sel.end }, cx),
            "home" => self.move_to(0, cx),
            "end" => self.move_to(self.text.len(), cx),
            "a" if command => {
                self.selected = 0..self.text.len();
                cx.notify();
            }
            "v" if command => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace(sel, &text, cx);
                }
            }
            "c" | "x" if command && !self.password && !sel.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.text[sel.clone()].to_string()));
                if stroke.key == "x" {
                    self.replace(sel, "", cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn move_to(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selected = at..at;
        cx.notify();
    }

    fn click(&mut self, position: Point<Pixels>) -> usize {
        match &self.layout {
            Some((line, bounds)) => {
                self.real_offset(line.closest_index_for_x(position.x - bounds.left()))
            }
            None => self.text.len(),
        }
    }

    fn utf8(&self, utf16: usize) -> usize {
        let mut seen = 0;
        for (i, c) in self.text.char_indices() {
            if seen >= utf16 {
                return i;
            }
            seen += c.len_utf16();
        }
        self.text.len()
    }

    fn utf16(&self, utf8: usize) -> usize {
        self.text[..utf8].encode_utf16().count()
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(&mut self, range: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        (!self.password).then(|| self.text[self.utf8(range.start)..self.utf8(range.end)].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let range = self.utf16(self.selected.start)..self.utf16(self.selected.end);
        Some(UTF16Selection { range, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.utf16(r.start)..self.utf16(r.end))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let range = range
            .map(|r| self.utf8(r.start)..self.utf8(r.end))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.replace(range, text, cx);
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        let start = range
            .as_ref()
            .map(|r| self.utf8(r.start))
            .or(self.marked.as_ref().map(|r| r.start))
            .unwrap_or(self.selected.start);
        self.replace_text_in_range(range, text, window, cx);
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
    }

    fn bounds_for_range(&mut self, _: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(&mut self, point: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let at = self.click(point);
        Some(self.utf16(at))
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        div()
            .id("text-input")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .h(px(42.))
            .px(px(14.))
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(if focused { theme::accent() } else { theme::glass_border() })
            .bg(theme::black_alpha(0.25))
            .text_size(px(14.))
            .text_color(theme::text())
            .cursor_text()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus);
                    let at = this.click(event.position);
                    this.move_to(at, cx);
                }),
            )
            .child(div().flex_1().min_w(px(0.)).overflow_hidden().child(element::InputText(cx.entity())))
            .when(self.password, |this| {
                this.child(
                    div()
                        .id("reveal")
                        .cursor_pointer()
                        // Значок рисуется сам: «○» из запасного шрифта крупнее, чем у оригинала.
                        .px(px(2.))
                        .mr(px(-1.))
                        .group("reveal")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.revealed = !this.revealed;
                            cx.notify();
                        }))
                        .child(div().size(px(7.)).rounded_full().border_1().border_color(theme::muted())
                            .group_hover("reveal", |d| d.border_color(theme::text()))
                            .when(self.revealed, |d| d.bg(theme::muted()))),
                )
            })
    }
}
