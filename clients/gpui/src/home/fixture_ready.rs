//! Обычная сборка фикстуры: без мыши и колеса, только ответ «готово».

use std::io::Write;

use gpui::Window;
use serde_json::Value;

pub(crate) fn apply(f: &Value, window: &mut Window) {
    let id = f["id"].as_str().unwrap_or_default().to_string();
    // Два кадра: первый рисует новое состояние, ко второму оно на экране.
    window.on_next_frame(move |window, _| {
        window.refresh();
        window.on_next_frame(move |_, _| {
            println!("ready {id}");
            let _ = std::io::stdout().flush();
        });
    });
}
