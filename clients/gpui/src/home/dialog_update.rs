//! Карточка «Доступно обновление» (`UpdateModal.tsx`, `.update-card`).

use gpui::{linear_color_stop, linear_gradient, Div};

use super::{dialog_parts::*, dialogs::*, *};

impl HomeView {
    pub(super) fn update_dialog(&self, u: UpdateView, cx: &mut Context<Self>) -> AnyElement {
        let h = cx.entity();
        let (h1, h2) = (h.clone(), h);
        let tint = |d: Div| d.rounded(px(theme::RADIUS_SM)).bg(theme::black_alpha(0.25)).border_1().border_color(gpui::rgba(0x3ca08c1a));
        let header_row = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(24.))
            .pt(px(24.))
            .child(
                div().size(px(44.)).flex().items_center().justify_center().rounded(px(12.)).bg(gpui::rgba(0x3ca08c1f)).border_1().border_color(gpui::rgba(0x3ca08c33))
                    .text_size(px(20.)).font_weight(FontWeight::BOLD).text_color(teal()).child("↑"),
            )
            .child(
                div().flex().flex_col().gap(px(4.))
                    .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).text_color(theme::text()).child("Доступно обновление"))
                    .child(
                        div().flex().items_center().gap(px(7.)).text_size(px(13.))
                            .child(div().text_color(theme::muted()).child(u.current.clone()))
                            .child(div().text_size(px(15.)).text_color(theme::dim()).child("→"))
                            .child(div().font_weight(FontWeight::BOLD).text_color(teal()).child(u.version.clone())),
                    ),
            );
        let notes = (!u.notes.is_empty()).then(|| {
            tint(div().mx(px(20.)).mt(px(16.)).overflow_hidden()).child(
                div().flex().flex_col()
                    .child(div().px(px(14.)).pt(px(10.)).text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(theme::muted()).child("ЧТО НОВОГО"))
                    .child(
                        div().id("update-notes").px(px(14.)).pt(px(6.)).pb(px(11.)).max_h(px(150.)).overflow_y_scroll().text_size(px(12.5)).line_height(px(20.))
                            .text_color(theme::text_alpha(0.8)).flex().flex_col().gap(px(4.))
                            .children(u.notes.lines().filter(|l| !l.trim().is_empty()).map(|l| {
                                let t = l.trim();
                                match t.strip_prefix(['•', '-', '*']).filter(|r| r.starts_with(' ')) {
                                    Some(rest) => div().pl(px(16.)).child(format!("•  {}", rest.trim())),
                                    None => div().child(t.replace("**", "")),
                                }
                            })),
                    ),
            )
        });
        let progress = u.installing.then(|| {
            tint(div().mx(px(20.)).mt(px(16.)).px(px(16.)).py(px(14.)).flex().flex_col().gap(px(12.)).bg(theme::black_alpha(0.28)))
                .child(
                    div().flex().items_center().gap(px(8.))
                        .children(u.phase.as_ref().map(|(i, _)| {
                            div().size(px(22.)).flex().items_center().justify_center().rounded(px(6.)).bg(gpui::rgba(0x3ca08c26)).text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(teal()).child(*i)
                        }))
                        .children(u.phase.as_ref().map(|(_, t)| div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(theme::text()).child(t.clone()))),
                )
                .child(bar(u.percent))
                .child(meta_row(&u.meta, u.percent.is_some()))
        });
        let error = u.error.clone().map(|e| {
            div().mx(px(20.)).mt(px(14.)).flex().items_start().gap(px(10.)).px(px(14.)).py(px(12.)).rounded(px(theme::RADIUS_SM)).bg(gpui::rgba(0xff78501f)).border_1().border_color(gpui::rgba(0xff78502e))
                .text_size(px(13.)).line_height(px(19.)).text_color(gpui::rgb(0xffb4a8))
                .child(div().size(px(20.)).flex_shrink_0().flex().items_center().justify_center().rounded_full().bg(gpui::rgba(0xff785026)).text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(gpui::rgb(0xff8a8a)).child("✕"))
                .child(div().flex_1().child(e))
        });
        let failed = u.error.is_some();
        let actions = div().flex().justify_end().gap(px(10.)).px(px(20.)).pt(px(18.)).pb(px(20.))
            .child(btn("upd-later", "Позже", Kind::Ghost, !u.installing, move |_, cx| h1.update(cx, |t, cx| t.close_dialog(None, cx))))
            .child(btn("upd-go", if failed { "Повторить" } else if u.installing { "Обновление…" } else { "Обновить" }, Kind::Primary, !u.installing, move |_, _| { let _ = &h2; }));
        let p = div()
            .id("update-card")
            .w(px(440.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(theme::RADIUS))
            .border_1()
            .border_color(gpui::rgba(0x50b4a026))
            .bg(linear_gradient(160., linear_color_stop(gpui::rgba(0x141e30eb), 0.), linear_color_stop(gpui::rgba(0x0c121ef5), 1.)))
            .shadow(vec![theme::glow_shadow(theme::black_alpha(0.4), 4., 40., 0.)])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(header_row)
            .children(notes)
            .children(progress)
            .children(error)
            .child(actions);
        overlay("update-back", gpui::rgba(0x05060cdb).into(), p.into_any_element(), None)
    }

}
