//! Остальные экраны оригинала: новости, сборка, кастомизация, игроки онлайн.

use super::*;
use super::ui;

const BUILD_TABS: [&str; 4] = ["Моды", "Краши", "Шейдеры", "Ресурспаки"];

impl HomeView {
    fn page(&self, title: &'static str, content: AnyElement, cx: &mut Context<Self>) -> gpui::Div {
        div().flex().flex_col().flex_1().min_h(px(0.)).child(self.page_header(title, None, cx)).child(content)
    }

    pub(crate) fn news_screen(&self, cx: &mut Context<Self>) -> impl IntoElement {
        self.page("Новости", self.news_feed(), cx)
    }

    pub(crate) fn build_screen(&self, tab: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let nav = self.side_nav(&BUILD_TABS, tab, |this, i, cx| this.open(Screen::Build(i), cx), cx);
        let body = match tab {
            0 => self.mods_tab(cx),
            1 => self.crash_list(),
            2 => self.packs_tab("shaderpacks", cx),
            _ => self.packs_tab("resourcepacks", cx),
        };
        let content = div().flex().flex_1().min_h(px(0.)).child(nav).child(body).into_any_element();
        self.page("Сборка", content, cx)
    }

    pub(crate) fn customize_screen(&self, tab: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let nav = self.side_nav(&["Скин", "Ник"], tab, |this, i, cx| this.open(Screen::Customize(i), cx), cx);
        if tab == 1 {
            let content = div().flex().flex_1().min_h(px(0.)).child(nav).child(self.nick_tab(cx));
            return self.page("Кастомизация", content.into_any_element(), cx);
        }
        let preview = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .w(px(260.))
            .child(skin_backend::image_element(self.first_frame.clone()))
            .child(ui::caption("Покрутите модель мышью"));
        let entity = cx.entity();
        let model_pick = move |i: usize, _: &mut Window, cx: &mut gpui::App| entity.update(cx, |this, cx| {
            this.prefs.model_choice = i;
            cx.notify();
        });
        let form = self.skin_form(model_pick, cx);
        let content = div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .child(nav)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_start()
                    .gap(px(24.))
                    .px(px(24.))
                    .py(px(20.))
                    .child(preview)
                    .child(form.flex_1()),
            )
            .into_any_element();
        self.page("Кастомизация", content, cx)
    }
}

pub(crate) fn body_note(text: &str) -> AnyElement {
    div()
        .flex_1()
        .px(px(24.))
        .py(px(20.))
        .child(ui::caption(text.to_string()).text_size(px(16.)))
        .into_any_element()
}

