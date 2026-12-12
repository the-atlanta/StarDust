//! Диалоги поверх экрана: подтверждение, замена Java, обновление лаунчера.
//!
//! Повторяют `ConfirmDialog.tsx`, `JavaRepairModal.tsx`, `UpdateModal.tsx` и
//! классы `.modal`, `.update-card` из `styles.css`. Здесь только вид:
//! данные (прогресс Java, версия обновления) подаёт вызывающий код.


use super::{dialog_parts::*, *};

/// Что делает «ОК» в диалоге подтверждения.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfirmAction {
    None,
    ResetSettings,
    DeepJavaSearch,
}

#[derive(Clone)]
pub(crate) enum JavaView {
    Installing { percent: Option<u32>, label: String },
    Done,
    Error(String),
}

#[derive(Clone, Default)]
pub(crate) struct UpdateView {
    pub current: String,
    pub version: String,
    pub notes: String,
    /// (иконка, подпись) фазы установки; `None` до нажатия «Обновить».
    pub phase: Option<(&'static str, String)>,
    pub installing: bool,
    pub percent: Option<u32>,
    pub meta: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub(crate) enum Dialog {
    Confirm { title: &'static str, body: String, danger: bool, ok: &'static str, action: ConfirmAction },
    Java(JavaView),
    Update(UpdateView),
}

pub(crate) fn reset_dialog() -> Dialog {
    Dialog::Confirm { title: "Сбросить настройки?", body: "Настройки лаунчера вернутся к значениям по умолчанию.".into(), danger: true, ok: "Сбросить", action: ConfirmAction::ResetSettings }
}

/// Снимки: STARDUST_GPUI_SCREEN=dialog:confirm|dialog:danger|dialog:java|dialog:java-error|dialog:update|dialog:update-busy.
pub(crate) fn debug_dialog() -> Option<Dialog> {
    let v = crate::env_gate::var("STARDUST_GPUI_SCREEN")?;
    let v = v.strip_prefix("dialog:")?;
    let upd = |busy: bool| UpdateView {
        current: "1.8.0".into(),
        version: "1.9.0".into(),
        notes: "• Новый экран настроек\n• Исправлены краши при запуске\n**Важно:** обновите Java".into(),
        phase: busy.then(|| ("↓", "Скачивание обновления".to_string())),
        installing: busy,
        percent: busy.then_some(42),
        meta: if busy { vec!["42%".into(), "3.1 МБ/с".into(), "~12с".into(), "18.4 МБ / 44.0 МБ".into()] } else { vec![] },
        error: None,
    };
    Some(match v {
        "confirm" => Dialog::Confirm { title: "Глубокий поиск Java", body: "Поиск по всем дискам может занять несколько минут. Продолжить?".into(), danger: false, ok: "Начать поиск", action: ConfirmAction::DeepJavaSearch },
        "danger" => reset_dialog(),
        "java" => Dialog::Java(JavaView::Installing { percent: Some(37), label: "Скачивание Java 21".into() }),
        "java-error" => Dialog::Java(JavaView::Error("Не удалось скачать сборку: нет соединения".into())),
        "update" => Dialog::Update(upd(false)),
        "update-busy" => Dialog::Update(upd(true)),
        _ => return None,
    })
}

impl HomeView {
    pub(crate) fn dialog_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.dialog.clone()?;
        Some(match d {
            Dialog::Confirm { title, body, danger, ok, action } => {
                let h = cx.entity();
                let (h1, h2, h3) = (h.clone(), h.clone(), h);
                let body = div().px(px(20.)).py(px(16.)).text_size(px(14.)).line_height(px(21.)).text_color(theme::muted()).child(body);
                let p = panel("confirm", 480.)
                    .child(header(title, None, Some(move |_: &mut Window, cx: &mut gpui::App| h1.update(cx, |t, cx| t.close_dialog(None, cx)))))
                    .child(body)
                    .child(footer(vec![
                        btn("confirm-cancel", "Отмена", Kind::Ghost, true, move |_, cx| h2.update(cx, |t, cx| t.close_dialog(None, cx))),
                        btn("confirm-ok", ok, if danger { Kind::Danger } else { Kind::Primary }, true, move |_, cx| {
                            h3.update(cx, |t, cx| t.close_dialog(Some(action), cx))
                        }),
                    ]));
                let h = cx.entity();
                overlay("confirm-back", theme::black_alpha(0.78), p.into_any_element(), Some(Box::new(move |_, cx| h.update(cx, |t, cx| t.close_dialog(None, cx)))))
            }
            Dialog::Java(v) => self.java_dialog(v, cx),
            Dialog::Update(u) => self.update_dialog(u, cx),
        })
    }

    pub(super) fn close_dialog(&mut self, action: Option<ConfirmAction>, cx: &mut Context<Self>) {
        self.dialog = None;
        if let Some(a) = action {
            self.run_confirmed(a, cx);
        }
        cx.notify();
    }

    fn java_dialog(&self, v: JavaView, cx: &mut Context<Self>) -> AnyElement {
        let h = cx.entity();
        let (title, busy) = match &v {
            JavaView::Installing { .. } => ("Обновляем Java", true),
            JavaView::Done => ("Java обновлена", false),
            JavaView::Error(_) => ("Не удалось обновить Java", false),
        };
        let text = |t: String| div().text_size(px(13.)).line_height(px(20.)).text_color(theme::text()).child(t);
        let body = match &v {
            JavaView::Installing { percent, label } => {
                let mut meta = Vec::new();
                meta.extend(percent.map(|p| format!("{p}%")));
                if !label.is_empty() {
                    meta.push(label.clone());
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(div().text_size(px(13.)).line_height(px(20.)).text_color(theme::muted()).child(
                        "Скачиваем сборку, где CVE-2026-114938 уже закрыта. Не закрывайте лаунчер — после загрузки старая Java будет заменена.",
                    ))
                    .child(bar(*percent))
                    .child(meta_row(&meta, percent.is_some()))
            }
            JavaView::Done => div().child(text("Установлена исправленная сборка. Лаунчер теперь будет запускать игру на ней — предупреждение уйдёт, как только обновится список.".into())),
            JavaView::Error(e) => div().child(
                text(e.clone()).px(px(12.)).py(px(10.)).rounded(px(6.)).bg(gpui::rgba(0xdc3c3c1f)).border_l_3().border_color(gpui::rgba(0xdc3c3ce6)),
            ),
        };
        let (h1, h2) = (h.clone(), h.clone());
        let mut buttons = Vec::new();
        if let JavaView::Error(_) = v {
            buttons.push(btn("java-close", "Закрыть", Kind::Ghost, true, move |_, cx| h1.update(cx, |t, cx| t.close_dialog(None, cx))));
            buttons.push(btn("java-retry", "Повторить", Kind::Primary, true, |_, _| {}));
        } else {
            buttons.push(btn("java-done", if busy { "Скачивание…" } else { "Готово" }, Kind::Primary, !busy, move |_, cx| h2.update(cx, |t, cx| t.close_dialog(None, cx))));
        }
        let p = panel("java-repair", 520.)
            .child(header(title, None, None::<fn(&mut Window, &mut gpui::App)>))
            .child(div().px(px(20.)).py(px(18.)).child(body))
            .child(footer(buttons));
        overlay("java-back", theme::black_alpha(0.78), p.into_any_element(), None)
    }

    /// Выполнить подтверждённое действие.
    fn run_confirmed(&mut self, action: ConfirmAction, cx: &mut Context<Self>) {
        match action {
            ConfirmAction::ResetSettings => self.reset_settings(cx),
            ConfirmAction::None | ConfirmAction::DeepJavaSearch => {}
        }
    }

    /// Настройки ядра и то, что клиент хранит у себя: вид и переключатели.
    fn reset_settings(&mut self, cx: &mut Context<Self>) {
        self.core.send(Command::ResetSettings);
        self.prefs.theme = 0;
        self.prefs.accent = 0;
        self.prefs.skin3d = true;
        self.prefs.memory_mb = super::section_game::MEMORY_MIN;
        self.animations_on = true;
        self.accent_open = false;
        self.java_path_seeded = false;
        self.java_path.clone().update(cx, |input, cx| input.set_text("", cx));
        self.set_custom_accent(theme::DEFAULT_CUSTOM, cx);
    }
}
