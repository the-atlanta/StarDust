//! Карточка последнего разбора краша на главном экране (CrashVerdictToast
//! оригинала): текст и статус — из истории крашей ядра, кнопка ведёт в
//! историю, крестик прячет именно этот разбор до нового краша.

use super::*;

impl HomeView {
    /// Последний разбор, если есть и ещё не закрыт пользователем.
    /// Ключ закрытия — статус+момент+текст: новый краш покажет карточку снова.
    fn latest_crash(&self) -> Option<(String, String, String)> {
        let entries = self.state.extras.crashes.as_ref()?.as_ref().ok()?;
        let entry = entries.last()?;
        let body = if !entry.summary.is_empty() { &entry.summary } else { &entry.text };
        if body.is_empty() {
            return None;
        }
        let key = format!("{}|{}|{}", entry.recorded_at_ms, entry.status, body);
        if key == self.crash_card_dismissed {
            return None;
        }
        Some((entry.status.clone(), body.clone(), key))
    }

    pub(crate) fn crash_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let (status, text, key) = self.latest_crash().unwrap();
        let failed = status == "failed";
        let title = if failed { "AI не смог разобрать краш" } else { "AI-разбор краша готов" };
        let excerpt: String = text.chars().take(300).collect();
        div()
            .id("crash-card")
            .absolute()
            .right(px(16.))
            .bottom(px(16.))
            .w(px(360.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(11.))
            .border_1()
            .border_color(theme::glass_border())
            .bg(theme::bg_elevated())
            .shadow(theme::shadow())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(theme::text()).child(title))
                    .child(
                        div()
                            .id("crash-card-close")
                            .cursor_pointer()
                            .text_color(theme::muted())
                            .child("✕")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.crash_card_dismissed = key.clone();
                                cx.notify();
                            })),
                    ),
            )
            .child(div().text_size(px(12.)).line_height(px(17.)).text_color(theme::text()).child(excerpt))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        ui::button("crash-card-history", "История крашей", false)
                            .h(px(32.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.crashes_open = true;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn crash_card_shown(&self) -> bool {
        self.latest_crash().is_some()
    }
}
