use super::*;

pub(crate) struct SearchTextElement {
    pub(crate) view: Entity<LogsView>,
}

pub(crate) struct SearchPrepaint {
    pub(crate) line: Option<gpui::ShapedLine>,
    pub(crate) cursor: Option<gpui::PaintQuad>,
    pub(crate) selection: Option<gpui::PaintQuad>,
}

impl IntoElement for SearchTextElement {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl gpui::Element for SearchTextElement {
    type RequestLayoutState = ();
    type PrepaintState = SearchPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: gpui::Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let view = self.view.read(cx);
        let query = view.query.clone();
        let selected_range = view.selected_range.clone();
        let cursor = view.cursor_offset();
        let style = window.text_style();

        let display_text = if query.is_empty() {
            "Фильтр по строкам…".to_string()
        } else {
            query.clone()
        };
        let text_color = if query.is_empty() {
            Hsla::from(theme::muted())
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked) = view.marked_range.as_ref() {
            vec![
                TextRun { len: marked.start, ..run.clone() },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: gpui::px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun { len: display_text.len() - marked.end, ..run },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text.into(), font_size, &runs, None);
        let cursor_pos = line.x_for_index(cursor);
        let (selection, cursor_quad) = if selected_range.is_empty() {
            (
                None,
                Some(gpui::fill(
                    gpui::Bounds::new(
                        gpui::point(bounds.left() + cursor_pos, bounds.top()),
                        gpui::size(gpui::px(1.5), bounds.bottom() - bounds.top()),
                    ),
                    Hsla::from(theme::accent()),
                )),
            )
        } else {
            (
                Some(gpui::fill(
                    gpui::Bounds::from_corners(
                        gpui::point(bounds.left() + line.x_for_index(selected_range.start), bounds.top()),
                        gpui::point(bounds.left() + line.x_for_index(selected_range.end), bounds.bottom()),
                    ),
                    Hsla::from(theme::accent_alpha(0.3)),
                )),
                None,
            )
        };
        SearchPrepaint { line: Some(line), cursor: cursor_quad, selection }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: gpui::Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.view.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        if let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection);
        }
        let line = prepaint.line.take().unwrap();
        line.paint(bounds.origin, window.line_height(), window, cx).ok();
        if focus_handle.is_focused(window) {
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        }
        self.view.update(cx, |view, _cx| {
            view.last_layout = Some(line);
            view.last_bounds = Some(bounds);
        });
    }
}

// ── Превью-данные (единственный мок) ─────────────────────────────
