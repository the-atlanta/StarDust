//! Отрисовка текста, выделения и курсора поля.

use gpui::{
    fill, point, px, relative, size, App, Bounds, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, PaintQuad, Pixels, Style,
    TextRun, Window,
};

use super::TextInput;
use crate::theme;

pub(super) struct InputText(pub Entity<TextInput>);

impl IntoElement for InputText {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for InputText {
    type RequestLayoutState = ();
    type PrepaintState = Option<(gpui::ShapedLine, PaintQuad)>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Self::PrepaintState {
        let input = self.0.read(cx);
        let style = window.text_style();
        let (shown, color): (String, Hsla) = if input.text.is_empty() {
            (input.placeholder.to_string(), theme::dim().into())
        } else if input.masked() {
            ("•".repeat(input.text.chars().count()), style.color)
        } else {
            (input.text.clone(), style.color)
        };
        let run = TextRun {
            len: shown.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(shown.into(), font_size, &[run], None);
        let from = line.x_for_index(input.shown_offset(input.selected.start));
        let to = line.x_for_index(input.shown_offset(input.selected.end));
        let height = bounds.size.height;
        let mark = if input.selected.is_empty() {
            fill(Bounds::new(point(bounds.left() + from, bounds.top()), size(px(1.5), height)), theme::accent())
        } else {
            fill(Bounds::new(point(bounds.left() + from, bounds.top()), size(to - from, height)), theme::accent_alpha(0.3))
        };
        Some((line, mark))
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), state: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        let focus = self.0.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let Some((line, mark)) = state.take() else { return };
        if focus.is_focused(window) {
            window.paint_quad(mark);
        }
        line.paint(bounds.origin, window.line_height(), window, cx).ok();
        self.0.update(cx, |input, _| input.layout = Some((line, bounds)));
    }
}
