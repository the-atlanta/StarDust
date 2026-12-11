use super::*;

impl LogsView {
    pub(crate) fn row(&self, entry: &LogEntry) -> impl IntoElement {
        let level = entry.level;
        let accent = match level {
            Level::Warn => Some(Hsla::from(theme::amber())),
            Level::Error => Some(Hsla::from(theme::danger())),
            _ => None,
        };
        let row = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(ROW_HEIGHT))
            .px(px(10.))
            .pl(px(9.))
            .font_family(mono_font())
            .text_size(px(FONT_SIZE))
            .border_l_2()
            .border_color(match accent {
                Some(color) => color,
                None => gpui::transparent_black(),
            })
            .when(level == Level::Error, |this| this.bg(Hsla::from(theme::danger()).opacity(0.07)))
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(84.))
                    .text_color(theme::muted())
                    .child(entry.time.clone()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(42.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(level.color())
                    .child(level.label()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(36.))
                    .text_color(if entry.source == LogSource::Game {
                        Hsla::from(theme::emerald())
                    } else {
                        Hsla::from(theme::accent())
                    })
                    .child(entry.source.tag()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(112.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(theme::text_alpha(0.55))
                    .child(format!("[{}]", entry.module)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(if level == Level::Error {
                        Hsla::from(theme::danger())
                    } else {
                        Hsla::from(theme::text()).opacity(0.9)
                    })
                    .child(entry.message.clone()),
            );
        row
    }
}
