use super::*;

#[test]
fn mini_regex_basics() {
    assert!(mini_regex_match("netty", "Netty 4.1 ok"));
    assert!(mini_regex_match("conn.*refused", "Connection refused by host"));
    assert!(mini_regex_match("^setting", "Setting user: x"));
    assert!(!mini_regex_match("^user", "Setting user: x"));
    assert!(mini_regex_match("warn|error", "an ERROR here"));
    assert!(mini_regex_match(r"\d*ms behind", "2043ms behind"));
    assert!(!mini_regex_match(r"^\d*s", "2043ms behind"));
    assert!(mini_regex_match("[a-z]+", "abc"));
    assert!(mini_regex_match("loaded [0-9]+ sounds", "Loaded 1284 sounds"));
}

#[test]
fn mock_filter_counts() {
    assert!(MOCK_ENTRIES.len() >= 40);
    let errors = MOCK_ENTRIES.iter().filter(|e| e.level == Level::Error).count();
    assert!(errors >= 3);
    let game = MOCK_ENTRIES.iter().filter(|e| e.source == SourceKind::Game).count();
    let launcher = MOCK_ENTRIES.iter().filter(|e| e.source == SourceKind::Launcher).count();
    assert!(game > 0 && launcher > 0);
    assert_eq!(game + launcher, MOCK_ENTRIES.len());
}

#[test]
fn substring_filter_is_case_insensitive() {
    let e = &MOCK_ENTRIES[0];
    assert!(entry_matches(e, "STABLE", false));
    assert!(!entry_matches(e, "no-such-text-zzz", false));
}
