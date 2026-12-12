//! Название и версия мода из `fabric.mod.json` внутри jar.

use std::io::{Cursor, Read as _};

/// Метаданные длиннее этого — не метаданные.
const MAX_META_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JarMeta {
    pub name: String,
    pub version: String,
    pub description: String,
    /// PNG значка из jar; пусто, если его нет или он слишком большой.
    pub icon: Vec<u8>,
}

/// Значок крупнее — не значок: в список модов он не идёт.
const MAX_ICON_BYTES: u64 = 256 * 1024;

/// `icon` — путь или набор `{ "размер": путь }`, берём самый крупный.
fn icon_path(meta: &serde_json::Value) -> Option<String> {
    match meta.get("icon")? {
        serde_json::Value::String(path) => Some(path.clone()),
        serde_json::Value::Object(sizes) => sizes
            .iter()
            .max_by_key(|(size, _)| size.parse::<u32>().unwrap_or(0))
            .and_then(|(_, path)| path.as_str().map(str::to_string)),
        _ => None,
    }
}

/// Описание в fabric.mod.json бывает строкой или текстовым компонентом
/// (`{"text": "…"}`) — оба вида приводим к строке.
fn description_of(meta: &serde_json::Value) -> String {
    match meta.get("description") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(other) => other
            .get("text")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_default(),
        None => String::new(),
    }
}

pub fn read_meta(jar: &[u8]) -> Option<JarMeta> {
    let mut archive = zip::ZipArchive::new(Cursor::new(jar)).ok()?;
    let mut text = String::new();
    archive
        .by_name("fabric.mod.json")
        .ok()?
        .take(MAX_META_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    let meta: serde_json::Value = serde_json::from_str(&text).ok()?;
    let field = |key: &str| meta.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let mut icon = Vec::new();
    if let Some(entry) = icon_path(&meta).and_then(|path| archive.by_name(&path).ok()) {
        if entry.size() <= MAX_ICON_BYTES && entry.take(MAX_ICON_BYTES).read_to_end(&mut icon).is_err() {
            icon.clear();
        }
    }
    Some(JarMeta {
        icon,
        name: field("name").or_else(|| field("id"))?,
        version: field("version").unwrap_or_default(),
        description: description_of(&meta),
    })
}

pub fn read(jar: &[u8]) -> Option<(String, String)> {
    read_meta(jar).map(|meta| (meta.name, meta.version))
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    #[test]
    fn reads_name_and_version() {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"{"id":"jade","name":"Jade","version":"26.2.11"}"#).unwrap();
        let jar = zip.finish().unwrap().into_inner();
        assert_eq!(super::read(&jar), Some(("Jade".into(), "26.2.11".into())));
        assert_eq!(super::read(b"not a zip"), None);
    }

    #[test]
    fn reads_description_string_and_text_component() {
        let make = |meta_json: &str| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(meta_json.as_bytes()).unwrap();
            zip.finish().unwrap().into_inner()
        };
        let plain = make(r#"{"id":"x","description":"Простой мод"}"#);
        assert_eq!(super::read_meta(&plain).unwrap().description, "Простой мод");
        let component = make(r#"{"id":"x","description":{"text":"Компонент"}}"#);
        assert_eq!(super::read_meta(&component).unwrap().description, "Компонент");
        let absent = make(r#"{"id":"x"}"#);
        assert_eq!(super::read_meta(&absent).unwrap().description, "");
    }
}
