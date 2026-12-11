use super::*;

pub(super) fn os_token() -> &'static str {
    if cfg!(target_os = "macos") {
        "osx"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

pub(super) fn native_classifier(lib: &LibraryEntry) -> Option<String> {
    lib.natives.as_ref().and_then(|map| map.get(os_token()).cloned())
}

pub(super) fn library_rel_path(lib: &LibraryEntry, classifier: Option<&str>) -> String {
    let mut parts = lib.name.split(':');
    let group = parts.next().unwrap_or("");
    let artifact = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("");
    // Современные natives (LWJGL) несут classifier четвёртой частью имени.
    // Без него jar натива ложится поверх основного jar той же версии.
    let classifier_suffix = match classifier.or_else(|| parts.next()) {
        Some(c) => format!("-{c}"),
        None => String::new(),
    };
    format!(
        "{}/{artifact}/{version}/{artifact}-{version}{classifier_suffix}.jar",
        group.replace('.', "/")
    )
}

pub(super) fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

