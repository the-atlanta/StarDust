//! Вкладки сборки: опциональные моды и история крашей.

use super::*;
use super::screens::body_note;
use super::ui;

/// Размер файла как в оригинале (formatBytes): "12.3 МБ".
fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["Б", "КБ", "МБ", "ГБ"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024. && unit < UNITS.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn switch(on: bool) -> gpui::Div {
    div()
        .w(px(48.))
        .h(px(28.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .rounded_full()
        .when(on, |d| d.bg(ui::accent_fill()))
        .when(!on, |d| d.bg(theme::white_alpha(0.12)).hover(|s| s.bg(theme::white_alpha(0.16))))
        .child(
            div()
                .size(px(22.))
                .ml(px(if on { 23. } else { 3. }))
                .rounded_full()
                .bg(if on { gpui::rgb(0x2a2a3c) } else { gpui::rgb(0xffffff) }),
        )
}

impl HomeView {
    pub(crate) fn mods_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(mods) = &self.state.mods else {
            return body_note(self.state.manifest_error.as_deref().unwrap_or("Список модов не получен от ядра."));
        };
        let optional: Vec<_> = mods.iter().filter(|m| m.optional).collect();
        if optional.is_empty() {
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .px(px(12.))
                .gap(px(10.))
                .child(body_note("В активной сборке нет дополнительных модов для настройки."))
                .child(ui::button("mods-refresh", "Обновить", false).h(px(36.)).on_click(cx.listener(|this, _, _, cx| {
                    this.core.send(Command::Refresh);
                    cx.notify();
                })))
                .into_any_element();
        }
        let query = self.mod_search.read(cx).text().trim().to_lowercase();
        let visible: Vec<_> = optional
            .iter()
            .filter(|m| query.is_empty() || m.name.to_lowercase().contains(&query) || m.id.to_lowercase().contains(&query))
            .collect();
        let on = optional.iter().filter(|m| m.enabled).count();
        let rows = visible.iter().enumerate().map(|(index, found)| {
            let (id, enabled) = (found.id.clone(), found.enabled);
            let title = match found.size_bytes {
                Some(size) => format!("{} · {}", found.name, format_size(size)),
                None => found.name.clone(),
            };
            div()
                .id(("mod", index))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, _| {
                    this.core.send(Command::SetMod { id: id.clone(), enabled: !enabled });
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(ui::heading(title).line_height(px(19.)))
                        .when(!found.description.is_empty(), |t| t.child(ui::caption(found.description.clone()).line_height(px(17.)))),
                )
                .child(switch(enabled))
        });
        div()
            .id("mod-list")
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(24.))
            .py(px(20.))
            .child(ui::caption("Дополнительные моды устанавливаются вместе со сборкой. Выключенные не загружаются игрой — включение применится при следующем запуске."))
            .child(div().mt(px(24.)).flex().justify_between().child(ui::heading("Моды"))
                .child(ui::caption(format!("включено {on} из {}", optional.len()))))
            .child(div().w_full().child(self.mod_search.clone()))
            // Пресетов у GPUI нет, поэтому все дополнительные моды - «Общие».
            .when(!visible.is_empty(), |list| {
                list.child(div().mt(px(16.)).text_size(px(11.)).line_height(px(15.)).font_weight(FontWeight::EXTRA_BOLD).text_color(theme::muted()).child("ОБЩИЕ"))
            })
            .children(rows)
            .when(visible.is_empty(), |list| {
                list.child(ui::caption(format!("По запросу «{}» ничего нет.", self.mod_search.read(cx).text().trim())))
            })
            .into_any_element()
    }

    /// Вкладки «Шейдеры»/«Ресурспаки»: ListPackFiles ядра (манифест +
    /// файлы на диске). Опциональный пак из манифеста переключается
    /// тем же SetModEnabled по совпадению пути; остальные перечислены
    /// с размером, выбор активного — в игре, как в оригинале.
    pub(crate) fn packs_tab(&self, folder: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let Some(packs) = &self.state.packs else {
            return body_note(self.state.manifest_error.as_deref().unwrap_or("Список файлов сборки не получен от ядра."));
        };
        let present: Vec<_> = packs.iter().filter(|p| p.kind == folder).collect();
        let query = self.pack_search.read(cx).text().trim().to_lowercase();
        let visible: Vec<_> = present
            .iter()
            .filter(|p| query.is_empty() || p.file_name.to_lowercase().contains(&query))
            .collect();
        let place = if folder == "shaderpacks" { "настройки графики (OptiFine/Iris)" } else { "настройки игры (Наборы ресурсов)" };
        let noun = if folder == "shaderpacks" { "шейдерпаков" } else { "ресурс-паков" };
        if present.is_empty() {
            return body_note(&format!(
                "В папке {folder} пока нет файлов. Файлы появятся здесь после установки сборки, выбор — в игре: {place}."
            ));
        }
        let toggle_of = |path: &str| {
            self.state
                .content
                .as_ref()
                .and_then(|c| c.iter().find(|m| m.path == path && m.optional))
                .map(|m| (m.id.clone(), m.enabled))
        };
        let rows = visible.iter().enumerate().map(|(index, found)| {
            let title = found.file_name.clone();
            let size = found.size_bytes.map(format_size).unwrap_or_default();
            let text = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(ui::heading(title))
                .when(!size.is_empty(), |t| t.child(ui::caption(size)));
            let row = div()
                .id((folder, index))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .py(px(6.))
                .child(text);
            match toggle_of(&found.path) {
                Some((id, enabled)) => row
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.core.send(Command::SetMod { id: id.clone(), enabled: !enabled });
                    }))
                    .child(switch(enabled)),
                None => row,
            }
        });
        div()
            .id("pack-list")
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(24.))
            .py(px(20.))
            .child(ui::caption(format!("Файлы в папке {folder}. Выбор активного пака — в игре: {place}.")))
            .child(div().h(px(1.)).bg(theme::glass_border()))
            .child(div().flex().justify_between().child(ui::heading(if folder == "shaderpacks" { "Шейдеры" } else { "Ресурспаки" }))
                .child(ui::caption(format!("файлов: {}", present.len()))))
            .child(div().w_full().child(self.pack_search.clone()))
            .children(rows)
            .when(visible.is_empty(), |list| {
                list.child(ui::caption(format!("По фильтру «{}» ничего нет.", self.pack_search.read(cx).text().trim())))
            })
            .child(ui::caption(format!("Всего {noun}: {}.", present.len())))
            .into_any_element()
    }

    pub(crate) fn crash_list(&self) -> AnyElement {
        let entries = match &self.state.extras.crashes {
            None => return body_note("Загружаем историю…"),
            Some(Err(error)) => return body_note(&format!("История крашей недоступна: {error}")),
            Some(Ok(entries)) => entries,
        };
        if entries.is_empty() {
            return body_note("Крашей не было. Если игра завершится аварийно, отчёт и разбор появятся здесь.");
        }
        div()
            .id("crash-list")
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(24.))
            .py(px(20.))
            .child(ui::caption(format!("{} записей", entries.len())))
            .when_some(self.state.extras.crashes_reason.as_deref(), |list, reason| {
                list.child(ui::caption(match reason {
                    "crash_history.local_only" => "Серверная история недоступна — показаны локальные отчёты.".to_string(),
                    "crash_history.unavailable" => "История недоступна: ни сервер, ни локальные отчёты.".to_string(),
                    other => other.to_string(),
                }))
            })
            .children(entries.iter().map(|entry| {
                let head = if !entry.summary.is_empty() { entry.summary.as_str() } else { &entry.text };
                let (edge, chip): (gpui::Rgba, Option<(String, gpui::Rgba, gpui::Rgba)>) = match (entry.severity.as_str(), entry.status.as_str()) {
                    ("critical", _) => (theme::danger(), Some(("критическая".into(), theme::danger(), gpui::white().into()))),
                    ("high", _) => (theme::play(), Some(("высокая".into(), theme::amber(), theme::bg_deep()))),
                    ("medium", _) => (theme::play(), Some(("средняя".into(), theme::sky(), gpui::white().into()))),
                    ("low", _) => (theme::play(), Some(("низкая".into(), theme::play(), theme::bg_deep()))),
                    (_, "failed") => (theme::danger(), Some(("разбор не удался".into(), gpui::rgba(0x9aa0b533), theme::muted()))),
                    (_, "pending") => (theme::muted(), Some(("ждёт разбора".into(), gpui::rgba(0x9aa0b533), theme::muted()))),
                    _ => (theme::muted(), None),
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .gap(px(6.))
                    .px(px(14.))
                    .py(px(12.))
                    .rounded(px(theme::RADIUS_SM))
                    .border_1()
                    .border_color(theme::glass_border())
                    .bg(theme::glass())
                    .relative()
                    .overflow_hidden()
                    .child(div().absolute().top(px(0.)).left(px(0.)).bottom(px(0.)).w(px(3.)).bg(edge))
                    .child(
                        div().flex().items_center().gap(px(8.)).h(px(20.)).text_size(px(12.))
                            .child(div().text_color(theme::muted()).child(crash_date(entry.recorded_at_ms)))
                            .child(div().flex_1())
                            .children(chip.map(|(t, bg, fg)| div().px(px(8.)).rounded_full().h(px(20.)).flex().items_center().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).bg(bg).text_color(fg).child(t)))
                            .child(div().text_color(theme::muted()).child("▸")),
                    )
                    .child(div().text_size(px(13.)).line_height(px(19.)).text_color(theme::text()).child(head.chars().take(240).collect::<String>()))
            }))
            .into_any_element()
    }
}

/// «05.12 19:11» по местному времени.
fn crash_date(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let Some(t) = crate::platform::local_tm(ms / 1000) else {
        return String::new();
    };
    format!("{:02}.{:02} {:02}:{:02}", t.tm_mday, t.tm_mon + 1, t.tm_hour, t.tm_min)
}

#[cfg(test)]
mod tests {
    use super::format_size;

    #[test]
    fn sizes_format_like_original() {
        assert_eq!(format_size(0), "0 Б");
        assert_eq!(format_size(512), "512 Б");
        assert_eq!(format_size(1536), "1.5 КБ");
        assert_eq!(format_size(12 * 1024 * 1024), "12.0 МБ");
    }
}
