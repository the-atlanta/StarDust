use super::*;
use crate::{BackendKind, LogLevel};
use std::str::FromStr;
use std::time::Duration;

#[test]
fn parse_backend_names() {
    assert_eq!(BackendKind::parse("auto"), Some(BackendKind::Auto));
    assert_eq!(BackendKind::parse("hyperdx"), Some(BackendKind::HyperDx));
    assert_eq!(BackendKind::parse("rustrak"), Some(BackendKind::Rustrak));
    assert_eq!(BackendKind::parse("off"), Some(BackendKind::Off));
}

#[test]
fn parse_backend_is_case_and_space_tolerant() {
    assert_eq!(BackendKind::parse(" AUTO "), Some(BackendKind::Auto));
    assert_eq!(BackendKind::parse("HyperDx"), Some(BackendKind::HyperDx));
    assert_eq!(BackendKind::parse(""), None);
    assert_eq!(BackendKind::parse("bogus"), None);
    assert_eq!(
        BackendKind::from_str("rustrak").ok(),
        Some(BackendKind::Rustrak)
    );
    assert!(BackendKind::from_str("bogus").is_err());
}

#[test]
fn backend_as_str_round_trip() {
    for kind in [
        BackendKind::Auto,
        BackendKind::HyperDx,
        BackendKind::Rustrak,
        BackendKind::Off,
    ] {
        assert_eq!(BackendKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(BackendKind::Auto.as_str(), "auto");
    assert_eq!(BackendKind::HyperDx.as_str(), "hyperdx");
}

#[test]
fn parse_log_level_names() {
    assert_eq!(LogLevel::parse("trace"), Some(LogLevel::Trace));
    assert_eq!(LogLevel::parse("debug"), Some(LogLevel::Debug));
    assert_eq!(LogLevel::parse("info"), Some(LogLevel::Info));
    assert_eq!(LogLevel::parse("warn"), Some(LogLevel::Warn));
    assert_eq!(LogLevel::parse("warning"), Some(LogLevel::Warn));
    assert_eq!(LogLevel::parse("error"), Some(LogLevel::Error));
    assert_eq!(parse_threshold("warning"), Some(LogLevel::Warn));
    assert_eq!(parse_threshold("bogus"), None);
}

#[test]
fn parse_log_level_rejects_unknown() {
    assert_eq!(LogLevel::parse(""), None);
    assert_eq!(LogLevel::parse("verbose"), None);
    assert_eq!(LogLevel::parse("WARN"), Some(LogLevel::Warn));
    assert_eq!(LogLevel::from_str("warning").ok(), Some(LogLevel::Warn));
    assert_eq!(LogLevel::Warn.as_str(), "warn");
}

#[test]
fn parse_duration_helpers() {
    assert_eq!(parse_duration_ms("1500"), Some(Duration::from_millis(1500)));
    assert_eq!(parse_duration_ms("0"), Some(Duration::ZERO));
    assert_eq!(parse_duration_ms("abc"), None);
    assert_eq!(parse_duration_ms("-5"), None);
    assert_eq!(parse_duration_ms(""), None);
    assert_eq!(parse_duration_s("300"), Some(Duration::from_secs(300)));
    assert_eq!(parse_duration_s(" 2 "), Some(Duration::from_secs(2)));
    assert_eq!(parse_duration_s("1.5"), None);
}

#[test]
fn non_empty_trimmed_treats_blank_as_absent() {
    assert_eq!(non_empty_trimmed(None), None);
    assert_eq!(non_empty_trimmed(Some(String::new())), None);
    assert_eq!(non_empty_trimmed(Some("   ".to_string())), None);
    assert_eq!(
        non_empty_trimmed(Some("  dsn ".to_string())),
        Some("dsn".to_string())
    );
}

#[test]
fn pick_falls_back_when_runtime_blank() {
    assert_eq!(
        pick(Some("runtime".to_string()), Some("compiled")),
        Some("runtime".to_string())
    );
    assert_eq!(
        pick(Some("  ".to_string()), Some("compiled")),
        Some("compiled".to_string())
    );
    assert_eq!(pick(None, None), None);
}

#[test]
fn resolve_dsn_precedence() {
    // Runtime primary wins over everything.
    assert_eq!(
        resolve_dsn(
            Some("rt-primary".to_string()),
            Some("rt-alias".to_string()),
            Some("ct-primary"),
            Some("ct-alias"),
        ),
        Some("rt-primary".to_string())
    );
    // Runtime alias wins when runtime primary absent (incl. blank),
    // and beats compile-time primary (runtime > compile-time).
    assert_eq!(
        resolve_dsn(
            Some(" ".to_string()),
            Some("rt-alias".to_string()),
            Some("ct-primary"),
            Some("ct-alias"),
        ),
        Some("rt-alias".to_string())
    );
    // Compile-time primary, then alias.
    assert_eq!(
        resolve_dsn(None, None, Some("ct-primary"), Some("ct-alias")),
        Some("ct-primary".to_string())
    );
    assert_eq!(
        resolve_dsn(None, None, None, Some("ct-alias")),
        Some("ct-alias".to_string())
    );
    assert_eq!(resolve_dsn(None, None, None, None), None);
}

#[test]
fn default_config_values() {
    let cfg = TelemetryConfig::default();
    assert_eq!(cfg.backend, BackendKind::Auto);
    assert_eq!(cfg.hyperdx_endpoint, None);
    assert_eq!(cfg.hyperdx_api_key, None);
    assert_eq!(cfg.rustrak_dsn, None);
    assert_eq!(cfg.healthcheck_timeout, Duration::from_millis(2000));
    assert_eq!(cfg.recheck_interval, Duration::from_secs(300));
    let expected_level = if cfg!(debug_assertions) {
        LogLevel::Debug
    } else {
        LogLevel::Warn
    };
    assert_eq!(cfg.log_threshold, expected_level);
    assert_eq!(default_log_level(), expected_level);
}
