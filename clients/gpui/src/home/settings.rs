//! Экран настроек 1:1 с `SettingsScreen.tsx`: навигация и разделы.

use super::*;

impl HomeView {
    pub(crate) fn settings_screen(&self, section: SettingsSection, cx: &mut Context<Self>) -> impl IntoElement {
        let labels = SettingsSection::ALL.map(SettingsSection::label);
        let active = SettingsSection::ALL.iter().position(|s| *s == section).unwrap_or(0);
        let nav = self.side_nav(&labels, active, |this, i, cx| this.open(Screen::Settings(SettingsSection::ALL[i]), cx), cx);
        let body: AnyElement = if section == SettingsSection::Logs && self.logs_open {
            div().flex_1().min_w(px(0.)).min_h(px(0.)).p(px(18.)).child(self.logs.clone()).into_any_element()
        } else {
            let children = match section {
                SettingsSection::Game => self.game_section(cx),
                SettingsSection::Interface => self.interface_section(cx),
                SettingsSection::Account => self.account_section(cx),
                SettingsSection::Logs => self.logs_section(cx),
                SettingsSection::About => self.about_section(cx),
            };
            self.page_body(children).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(self.page_header("Настройки", matches!(section, SettingsSection::Game | SettingsSection::Interface).then_some("Сохранено"), cx))
            .child(div().flex().flex_1().min_h(px(0.)).child(nav).child(body))
    }
}
