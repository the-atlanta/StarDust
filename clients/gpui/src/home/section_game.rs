//! Раздел настроек «Игра»: память, Java, прокси — всё в ядро.

use super::*;
use super::ui;

pub(crate) const MEMORY_MIN: u32 = 4096;

/// (ключ настройки ядра, заголовок карточки, пояснение) — как JavaProvider оригинала.
const JAVA_PROVIDERS: [(&str, &str, &str); 7] = [
    ("auto", "Автоматически", "Лаунчер сам выберет лучший вариант: Java лаунчера, системную или предложит скачать."),
    ("temurin", "Java лаунчера: Temurin", "Использовать Eclipse Temurin {java} из managed runtime лаунчера."),
    ("corretto", "Java лаунчера: Corretto", "Использовать Amazon Corretto {java} из managed runtime лаунчера."),
    ("microsoft", "Java лаунчера: Microsoft", "Использовать Microsoft Build of OpenJDK {java} из managed runtime лаунчера."),
    ("zulu", "Java лаунчера: Zulu", "Использовать Azul Zulu {java} из managed runtime лаунчера."),
    ("system", "Системная Java", "Использовать Java из PATH/JAVA_HOME. Подходит, если вы сами управляете Java."),
    ("custom", "Свой путь", "Указать конкретный java/java.exe или выбрать его из установленных ниже."),
];

fn path_save(this: &mut HomeView, cx: &mut Context<HomeView>) {
    let path = this.java_path.read(cx).text().trim().to_string();
    if !path.is_empty() {
        this.core.send(Command::SetJavaCustomPath(path));
        this.core.send(Command::SetJavaProvider("custom".into()));
    }
    cx.notify();
}

/// Верхняя граница памяти: 75% физической, как MemoryLimits оригинала.
pub(crate) fn memory_max_mb() -> u32 {
    let total = total_memory_mb();
    let max = (total / 4 * 3) as u32;
    max.max(MEMORY_MIN)
}

impl HomeView {
    pub(crate) fn game_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let memory_max = memory_max_mb();
        let memory = self.prefs.memory_mb.clamp(MEMORY_MIN, memory_max);
        let share = (memory - MEMORY_MIN) as f32 / (memory_max - MEMORY_MIN).max(1) as f32;
        let step = |id: &'static str, label: &'static str, delta: i32, cx: &mut Context<Self>| {
            let edge = if delta < 0 { memory <= MEMORY_MIN } else { memory >= memory_max };
            if edge {
                return div().flex().items_center().justify_center().w(px(28.)).h(px(28.)).rounded(px(theme::RADIUS_SM))
                    .border_1().border_color(theme::glass_border()).bg(theme::white_alpha(0.06)).opacity(0.5)
                    .text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(theme::text()).child(label)
                    .into_any_element();
            }
            ui::button(id, label, false).w(px(28.)).h(px(28.)).px(px(0.)).on_click(cx.listener(move |this, _, _, cx| {
                let next = (this.prefs.memory_mb as i32 + delta).clamp(MEMORY_MIN as i32, memory_max as i32) as u32;
                if next != this.prefs.memory_mb {
                    this.prefs.memory_mb = next;
                    this.core.send(Command::SetMemory(next));
                }
                cx.notify();
            }))
            .into_any_element()
        };
        let slider = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(ui::caption(format!("Память для Minecraft: {memory} МБ")).text_size(px(13.)))
            .child(ui::caption(format!("От 4096 МБ до 75% физической памяти этого компьютера ({} МБ всего).", total_memory_mb())))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(step("memory-minus", "−", -512, cx))
                    .child(
                        self.memory_track(memory_max, cx)
                            .relative()
                            .flex_1()
                            .h(px(8.))
                            .rounded_full()
                            .bg(theme::white_alpha(0.1))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(-6.))
                                    .left(gpui::relative(share * 0.97))
                                    .w(px(20.))
                                    .h(px(20.))
                                    .rounded_full()
                                    .bg(ui::accent_fill()),
                            ),
                    )
                    .child(step("memory-plus", "+", 512, cx)),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(ui::caption(format!("{MEMORY_MIN} МБ")))
                    .child(ui::caption(format!("{memory_max} МБ"))),
            );

        // Java: карточки поставщика пишут java_provider в настройки ядра;
        // список установленных — ListJavaRuntimes того же ядра.
        let provider = self.state.java_provider.clone().unwrap_or_default();
        // Ядро сообщает мажор Java под текущую сборку; до ответа - 25.
        let major = self.state.java.as_ref().map(|j| j.major).filter(|m| *m > 0).unwrap_or(25);
        // `.java-provider-grid`: repeat(auto-fit, minmax(240px, 1fr)), зазор 10.
        let grid = (self.view_width - 350.).clamp(240., 1030.);
        let columns = ((grid + 10.) / 250.).floor().max(1.);
        let card_width = (grid - 10. * (columns - 1.)) / columns;
        let provider_cards: Vec<AnyElement> = JAVA_PROVIDERS
            .iter()
            .enumerate()
            .map(|(i, (key, title, note))| {
                let on = provider == *key;
                let key = (*key).to_string();
                let default = key == "temurin";
                div()
                    .id(("java", i))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .w(px(card_width))
                    .min_h(px(104.))
                    .px(px(14.))
                    .py(px(12.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if on { theme::accent() } else { gpui::rgba(0x4b527273) })
                    .bg(if on { theme::accent_alpha(0.16) } else { theme::black_alpha(0.18) })
                    .cursor_pointer()
                    .when(!on, |d| d.hover(|s| s.border_color(theme::accent_alpha(0.45)).bg(theme::accent_alpha(0.08))
                        .shadow(vec![theme::glow_shadow(theme::accent_alpha(0.25), 4., 16., -6.)])))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.core.send(Command::SetJavaProvider(key.clone()));
                        cx.notify();
                    }))
                    .child(div().flex().items_center().gap(px(8.)).child(ui::heading(*title).min_w(px(0.)).line_height(px(17.))).when(default, |d| {
                        d.child(ui::badge("по умолчанию", false))
                    }))
                    .child(ui::caption(note.replace("{java}", &major.to_string())))
                    .into_any_element()
            })
            .collect();
        let active_path = self.state.java.as_ref().filter(|j| j.ready).map(|j| j.path.clone());
        let installed: Vec<AnyElement> = match &self.state.java_list {
            None => vec![ui::caption("Список установленных Java загружается…").into_any_element()],
            Some(list) if list.is_empty() => {
                vec![ui::caption("Установленные Java не найдены — запуск скачает подходящую.").into_any_element()]
            }
            Some(list) => list
                .iter()
                .enumerate()
                .map(|(i, java)| {
                    let title = if java.version_string.is_empty() {
                        format!("Java {} · {}", java.major, if java.vendor.is_empty() { "?" } else { &java.vendor })
                    } else {
                        format!("Java {} · {}", java.major, java.version_string)
                    };
                    let note = format!("{} · {}", if java.source.is_empty() { "установка" } else { &java.source }, java.path);
                    let path = java.path.clone();
                    let chosen = active_path.as_deref() == Some(java.path.as_str());
                    div()
                        .id(("java-installed", i))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .when(chosen, |d| d.bg(theme::accent_alpha(0.18)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.core.send(Command::SetJavaCustomPath(path.clone()));
                            this.core.send(Command::SetJavaProvider("custom".into()));
                            cx.notify();
                        }))
                        .child(ui::heading(title))
                        .child(ui::caption(note))
                        .into_any_element()
                })
                .collect(),
        };
        let cve: Vec<AnyElement> = self
            .state
            .java
            .as_ref()
            .and_then(|j| j.cve_warning.as_ref())
            .map(|w| vec![ui::caption(w.clone()).into_any_element()])
            .unwrap_or_default();
        let custom_path: Vec<AnyElement> = if provider == "custom" {
            vec![
                div().w(px(320.)).child(self.java_path.clone()).into_any_element(),
                ui::button("java-custom-save", "Сохранить путь", false)
                    .h(px(36.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        path_save(this, cx);
                    }))
                    .into_any_element(),
            ]
        } else {
            Vec::new()
        };
        let proxy_labels = ["Встроенный", "SOCKS5", "Системный", "Без прокси"];
        let proxy_keys = ["builtin", "builtin_socks", "system", "none"];
        let proxy_active = proxy_keys
            .iter()
            .position(|k| self.state.proxy_type.as_deref() == Some(*k))
            .unwrap_or(0);
        let entity = cx.entity();
        let proxy_pick = {
            let entity = entity.clone();
            move |i: usize, _: &mut Window, cx: &mut gpui::App| {
                entity.update(cx, |this, cx| {
                    this.core.send(Command::SetProxy(proxy_keys[i].to_string()));
                    cx.notify();
                })
            }
        };
        let java = ui::panel()
            .gap(px(12.))
            .rounded(px(theme::RADIUS))
            .child(ui::heading("Java и сеть"))
            .child(ui::caption("Java и прокси обычно не нужно менять. Эти параметры полезны для диагностики запуска, корпоративных сетей и ручной настройки JVM."))
            .child(div().h(px(1.)).bg(theme::glass_border()))
            // `.java-card__head`: текст слева, колонка кнопок справа (высотой 80).
            .child(div().flex().gap(px(12.)).child(
                div().flex().flex_col().flex_1().min_w(px(0.)).justify_center().gap(px(2.))
                    .child(ui::heading("Java"))
                    .child(ui::caption(format!("Сборка требует Java {major}+. По умолчанию лаунчер использует скачанную Java Temurin; для Java 21 доступны также Corretto, Microsoft и Zulu."))),
            ).child(
                div().flex().flex_col().flex_shrink_0().items_end().h(px(80.)).child(
                    ui::button("java-refresh", "Обновить список", false).h(px(36.)).on_click(cx.listener(|this, _, _, cx| {
                        this.core.send(Command::Refresh);
                        cx.notify();
                    })),
                ),
            ))
            .children(cve)
            .child(div().mt(px(6.)).flex().flex_wrap().gap(px(10.)).children(provider_cards))
            .children(custom_path)
            .child(ui::heading("Установленные Java"))
            .children(installed)
            .child(div().h(px(1.)).bg(theme::glass_border()))
            .child(ui::heading("Прокси-сервер"))
            .child(ui::caption("Меняйте только если загрузки не проходят напрямую или сеть требует специальный маршрут."))
            .child(ui::segmented("proxy", &proxy_labels, proxy_active, proxy_pick));
        vec![slider.into_any_element(), java.into_any_element()]
    }
}

fn total_memory_mb() -> u64 {
    crate::platform::total_memory_mb()
}
