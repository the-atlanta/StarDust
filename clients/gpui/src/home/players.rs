//! Модалки поверх экрана: игроки онлайн и история крашей.

use std::sync::Arc;

use super::*;

impl HomeView {
    fn modal(&self, title: &'static str, count: Option<String>, content: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let close = move |_: &mut Window, cx: &mut gpui::App| {
            entity.update(cx, |this, cx| {
                this.players_open = false;
                this.crashes_open = false;
                cx.notify();
            })
        };
        let panel = dialog_parts::panel("modal", 560.).h(px(560.)).child(dialog_parts::header(title, count, Some(close.clone()))).child(content);
        dialog_parts::overlay("modal-back", theme::black_alpha(0.78), panel.into_any_element(), Some(Box::new(close)))
    }

    pub(crate) fn crashes_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        self.modal("История крашей", None, self.crash_list(), cx)
    }

    pub(crate) fn players_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let server = &self.profile.server;
        let count = server.players.map(|n| match server.max_players {
            Some(max) => format!("{n}/{max}"),
            None => n.to_string(),
        });
        let content = if server.player_names.is_empty() {
            screens::body_note("Сейчас никого или сервер не отдаёт список игроков.")
        } else {
            div()
                .id("players-list")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .content_start()
                .gap(px(10.))
                .p(px(16.))
                .children(server.player_names.iter().map(|name| {
                    let face = self.state.extras.avatars.get(name).map(|png: &Arc<Vec<u8>>| {
                        img(Arc::new(Image::from_bytes(gpui::ImageFormat::Png, png.to_vec()))).size(px(48.)).rounded(px(11.))
                    });
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .w(px(258.))
                        .h(px(70.))
                        .px(px(10.))
                        .rounded(px(11.))
                        .border_1()
                        .border_color(theme::glass_border())
                        .bg(theme::white_alpha(0.03))
                        .child(div().size(px(48.)).flex_shrink_0().children(face))
                        .child(div().flex_1().min_w(px(0.)).truncate().text_size(px(14.)).font_weight(FontWeight::BOLD).text_color(theme::text()).child(name.clone()))
                }))
                .into_any_element()
        };
        self.modal("Игроки онлайн", count, content, cx)
    }
}
