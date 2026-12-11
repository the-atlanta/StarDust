//! Тема и акцент: в протоколе ядра таких настроек нет, поэтому хранятся
//! в конфиге клиента.

use super::*;

fn path() -> std::path::PathBuf {
    crate::skin::cache_dir().with_file_name("gpui-appearance.json")
}

/// Прочитать выбор при старте и применить.
pub(crate) fn load_appearance() -> (usize, usize) {
    let value: serde_json::Value = std::fs::read_to_string(path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let pick = |key: &str, max: u64| value.get(key).and_then(|v| v.as_u64()).unwrap_or(0).min(max) as usize;
    let chosen = (pick("theme", 1), pick("accent", 2));
    if let Some(hex) = value.get("customHex").and_then(|v| v.as_str()).and_then(parse_hex) {
        theme::set_custom(hex);
    }
    theme::set_appearance(chosen.0, chosen.1);
    chosen
}

/// Строгий разбор `#RRGGBB` / `RRGGBB` (как `normalizeCustomHex`).
pub(crate) fn parse_hex(text: &str) -> Option<u32> {
    let raw = text.trim().trim_start_matches('#');
    (raw.len() == 6 && raw.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(raw, 16).ok()).flatten()
}

impl HomeView {
    pub(crate) fn apply_appearance(&mut self, cx: &mut Context<Self>) {
        let (look, accent) = (self.prefs.theme, self.prefs.accent);
        theme::set_appearance(look, accent);
        let json = serde_json::json!({ "theme": look, "accent": accent, "customHex": format!("#{:06x}", theme::custom_hex()) });
        if let Err(error) = std::fs::write(path(), json.to_string()) {
            eprintln!("appearance not saved: {error}");
        }
        // Фон пересчитается в следующем кадре под новые цвета.
        self.aurora = None;
        cx.notify();
    }
}
