//! Правила `rules` из version.json (отбор библиотек и JVM-аргументов под ОС).

use serde_json::Value;

use super::paths::os_token;

/// Пустой список — разрешено; иначе решает последнее совпавшее правило.
/// Правила с `features` (демо, разрешение, quickPlay) не включаются.
pub(super) fn allowed(rules: &[Value]) -> bool {
    if rules.is_empty() {
        return true;
    }
    let mut verdict = false;
    for rule in rules {
        if rule.get("features").is_some() {
            continue;
        }
        let os = rule.get("os");
        let name_ok = os
            .and_then(|o| o.get("name"))
            .and_then(Value::as_str)
            .map_or(true, |name| name == os_token());
        let arch_ok = os
            .and_then(|o| o.get("arch"))
            .and_then(Value::as_str)
            .map_or(true, |arch| arch == std::env::consts::ARCH);
        if name_ok && arch_ok {
            verdict = rule.get("action").and_then(Value::as_str) == Some("allow");
        }
    }
    verdict
}

/// Разворачивает `arguments.jvm`: строки и объекты `{rules, value}`.
pub(super) fn jvm_args(raw: &[Value]) -> Vec<String> {
    let mut args = Vec::new();
    for entry in raw {
        let value = match entry {
            Value::String(_) => entry,
            Value::Object(map) => {
                let rules = map.get("rules").and_then(Value::as_array);
                match map.get("value") {
                    Some(value) if allowed(rules.map_or(&[][..], Vec::as_slice)) => value,
                    _ => continue,
                }
            }
            _ => continue,
        };
        match value {
            Value::String(arg) => args.push(arg.clone()),
            Value::Array(items) => {
                args.extend(items.iter().filter_map(Value::as_str).map(str::to_string))
            }
            _ => {}
        }
    }
    args
}
