use super::*;

impl Render for LogsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.variant {
            Variant::Console => self.render_console(window, cx).into_any_element(),
            Variant::Flow => self.render_flow(window, cx).into_any_element(),
            Variant::Glass => self.render_glass(window, cx).into_any_element(),
        }
    }
}
