use super::*;

#[test]
fn mock_provider_has_entries() {
    let entries = preview_entries();
    assert_eq!(entries.len(), 42);
    assert!(entries.iter().any(|entry| entry.level == Level::Error));
    assert!(entries.iter().any(|entry| entry.source == LogSource::Game));
    assert!(entries.iter().any(|entry| entry.source == LogSource::Launcher));
}

#[test]
fn real_regex_filters_entries() {
    let entries = preview_entries();
    let regex = Regex::new(r"ERROR|WARN").unwrap();
    let matched = entries.iter().filter(|entry| regex.is_match(&entry.plain())).count();
    let expected = entries.iter().filter(|entry| matches!(entry.level, Level::Warn | Level::Error)).count();
    assert_eq!(matched, expected);
    assert!(matched > 0);
}

#[test]
#[allow(clippy::invalid_regex)] // битый шаблон — предмет теста
fn invalid_regex_is_reported_not_empty() {
    assert!(Regex::new("([").is_err());
    let error = Regex::new("([").unwrap_err().to_string();
    assert!(!error.is_empty(), "у ошибки есть текст для inline-подсказки");
}

#[test]
fn plain_line_contains_all_fields() {
    let entry = LogEntry {
        time: "10:00:00.000".into(),
        level: Level::Warn,
        source: LogSource::Game,
        module: "minecraft".into(),
        message: "test".into(),
    };
    let plain = entry.plain();
    assert!(plain.contains("WARN"));
    assert!(plain.contains("GAME"));
    assert!(plain.contains("[minecraft]"));
    assert!(plain.contains("test"));
}

#[test]
fn wheel_up_releases_tail_and_bottom_reattaches() {
    use super::state::follow_after_wheel as f;
    assert!(!f(true, 20., -400., 400.));
    assert!(!f(false, -20., -100., 400.));
    assert!(f(false, -20., -395., 400.));
    assert!(f(true, 20., 0., 0.));
    assert!(!f(false, 0., -400., 400.));
}
