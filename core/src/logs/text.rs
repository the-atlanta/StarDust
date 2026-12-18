
pub(super) fn find_ascii_ci(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    use std::hint::unlikely;
    if unlikely(needle.is_empty() || haystack.len() < needle.len() || from > haystack.len() - needle.len()) {
        if from == 0 && haystack.len() == needle.len() {
            // fallthrough к общему пути ниже
        } else if from > haystack.len().saturating_sub(needle.len()) {
            return None;
        }
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
        .map(|pos| pos + from)
}

pub(super) fn is_value_terminator(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t' | b'\n' | b'\r' | b'&' | b'"' | b'\'' | b'<' | b'>' | b';' | b','
    )
}

/// Заменяет значение после `key` (с пропуском указанных служебных слов,
/// напр. `Bearer` после `Authorization:`) на `[REDACTED]`.
pub(super) fn redact_after_key(input: &str, key: &str, skip_words: &[&str]) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while let Some(found) = find_ascii_ci(bytes, key.as_bytes(), cursor) {
        let mut value_start = found + key.len();
        // Пробелы между ключом и значением.
        while value_start < bytes.len() && matches!(bytes[value_start], b' ' | b'\t') {
            value_start += 1;
        }
        // Служебные слова (Bearer) не трогаем.
        for word in skip_words {
            if bytes.len() >= value_start + word.len()
                && bytes[value_start..value_start + word.len()].eq_ignore_ascii_case(word.as_bytes())
            {
                let after = value_start + word.len();
                if after >= bytes.len() || is_value_terminator(bytes[after]) {
                    value_start = after;
                    while value_start < bytes.len() && matches!(bytes[value_start], b' ' | b'\t') {
                        value_start += 1;
                    }
                }
            }
        }
        let mut value_end = value_start;
        while value_end < bytes.len() && !is_value_terminator(bytes[value_end]) {
            value_end += 1;
        }
        out.push_str(&input[cursor..value_start]);
        if value_end > value_start {
            out.push_str("[REDACTED]");
        }
        cursor = value_end;
    }
    out.push_str(&input[cursor..]);
    out
}

/// Вырезает значения секретов: после `Authorization:` (с сохранением
/// схемы `Bearer`), после `Bearer `, `token=`, `access_token=`.
pub fn redact(message: &str) -> String {
    let step1 = redact_after_key(message, "Authorization:", &["Bearer"]);
    let step2 = redact_after_key(&step1, "Bearer", &[]);
    let step3 = redact_after_key(&step2, "access_token=", &[]);
    redact_after_key(&step3, "token=", &[])
}

// ---------- LogHub ----------

