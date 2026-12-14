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
        pick(Some("runtime".to_string()), Some("compiled".to_string())),
        Some("runtime".to_string())
    );
    assert_eq!(
        pick(Some("  ".to_string()), Some("compiled".to_string())),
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
            Some("ct-primary".to_string()),
            Some("ct-alias".to_string()),
        ),
        Some("rt-primary".to_string())
    );
    // Runtime alias wins when runtime primary absent (incl. blank),
    // and beats compile-time primary (runtime > compile-time).
    assert_eq!(
        resolve_dsn(
            Some(" ".to_string()),
            Some("rt-alias".to_string()),
            Some("ct-primary".to_string()),
            Some("ct-alias".to_string()),
        ),
        Some("rt-alias".to_string())
    );
    // Compile-time primary, then alias.
    assert_eq!(
        resolve_dsn(
            None,
            None,
            Some("ct-primary".to_string()),
            Some("ct-alias".to_string())
        ),
        Some("ct-primary".to_string())
    );
    assert_eq!(
        resolve_dsn(None, None, None, Some("ct-alias".to_string())),
        Some("ct-alias".to_string())
    );
    assert_eq!(resolve_dsn(None, None, None, None), None);
}

#[test]
fn debug_output_redacts_secret_values() {
    let cfg = TelemetryConfig {
        hyperdx_api_key: Some("sentinel-hyperdx-key-12345".to_string()),
        rustrak_dsn: Some("sentinel-rustrak-dsn-67890".to_string()),
        ..TelemetryConfig::default()
    };
    let shown = format!("{cfg:?}");
    assert!(!shown.contains("sentinel-hyperdx-key-12345"), "{shown}");
    assert!(!shown.contains("sentinel-rustrak-dsn-67890"), "{shown}");
    assert!(shown.contains("hyperdx_api_key: <set>"), "{shown}");
    assert!(shown.contains("rustrak_dsn: <set>"), "{shown}");
    assert!(shown.contains("backend: Auto"), "{shown}");
    assert!(shown.contains("15s"), "{shown}");

    let unset = format!("{:?}", TelemetryConfig::default());
    assert!(unset.contains("hyperdx_api_key: <unset>"), "{unset}");
    assert!(unset.contains("rustrak_dsn: <unset>"), "{unset}");
    assert!(!unset.contains("<set>"), "{unset}");
}

#[test]
fn default_config_values() {
    let cfg = TelemetryConfig::default();
    assert_eq!(cfg.backend, BackendKind::Auto);
    assert_eq!(cfg.hyperdx_endpoint, None);
    assert_eq!(cfg.hyperdx_api_key, None);
    assert_eq!(cfg.rustrak_dsn, None);
    assert_eq!(cfg.healthcheck_timeout, Duration::from_millis(15000));
    assert_eq!(cfg.recheck_interval, Duration::from_secs(300));
    let want = [LogLevel::Warn, LogLevel::Debug][cfg!(debug_assertions) as usize];
    assert_eq!(cfg.log_threshold, want);
    assert_eq!(default_log_level(), want);
}

fn fake_source<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        pairs
            .iter()
            .find_map(|&(k, v)| (k == name).then_some(v.to_string()))
    }
}

#[test]
fn from_sources_invalid_runtime_backend_falls_back_to_valid_compiled() {
    let runtime = fake_source(&[("STARDUST_TELEMETRY_BACKEND", "bogus")]);
    let compiled = fake_source(&[("STARDUST_TELEMETRY_BACKEND", "rustrak")]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(cfg.backend, BackendKind::Rustrak);
}

#[test]
fn from_sources_valid_runtime_backend_wins_over_compiled() {
    let runtime = fake_source(&[("STARDUST_TELEMETRY_BACKEND", "off")]);
    let compiled = fake_source(&[("STARDUST_TELEMETRY_BACKEND", "hyperdx")]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(cfg.backend, BackendKind::Off);
}

#[test]
fn from_sources_all_invalid_fields_fall_back_to_defaults() {
    let runtime = fake_source(&[
        ("STARDUST_TELEMETRY_BACKEND", "bogus"),
        ("STARDUST_TELEMETRY_LEVEL", "bogus"),
        ("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS", "abc"),
        ("STARDUST_TELEMETRY_RECHECK_INTERVAL_S", "xyz"),
    ]);
    let compiled = fake_source(&[
        ("STARDUST_TELEMETRY_BACKEND", "also-bogus"),
        ("STARDUST_TELEMETRY_LEVEL", "also-bogus"),
        ("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS", "-1"),
        ("STARDUST_TELEMETRY_RECHECK_INTERVAL_S", "1.5"),
    ]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(cfg.backend, BackendKind::Auto);
    assert_eq!(cfg.log_threshold, default_log_level());
    assert_eq!(cfg.healthcheck_timeout, Duration::from_millis(15000));
    assert_eq!(cfg.recheck_interval, Duration::from_secs(300));
}

#[test]
fn from_sources_invalid_runtime_numbers_and_level_fall_back_to_valid_compiled() {
    let runtime = fake_source(&[
        ("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS", "abc"),
        ("STARDUST_TELEMETRY_RECHECK_INTERVAL_S", "-5"),
        ("STARDUST_TELEMETRY_LEVEL", "bogus"),
    ]);
    let compiled = fake_source(&[
        ("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS", "1500"),
        ("STARDUST_TELEMETRY_RECHECK_INTERVAL_S", "60"),
        ("STARDUST_TELEMETRY_LEVEL", "info"),
    ]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(cfg.healthcheck_timeout, Duration::from_millis(1500));
    assert_eq!(cfg.recheck_interval, Duration::from_secs(60));
    assert_eq!(cfg.log_threshold, LogLevel::Info);
}

#[test]
fn from_sources_valid_runtime_numbers_and_level_win_over_compiled() {
    let runtime = fake_source(&[
        ("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS", "500"),
        ("STARDUST_TELEMETRY_RECHECK_INTERVAL_S", "30"),
        ("STARDUST_TELEMETRY_LEVEL", "error"),
    ]);
    let compiled = fake_source(&[
        ("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS", "1500"),
        ("STARDUST_TELEMETRY_RECHECK_INTERVAL_S", "60"),
        ("STARDUST_TELEMETRY_LEVEL", "trace"),
    ]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(cfg.healthcheck_timeout, Duration::from_millis(500));
    assert_eq!(cfg.recheck_interval, Duration::from_secs(30));
    assert_eq!(cfg.log_threshold, LogLevel::Error);
}

#[test]
fn from_sources_string_fields_pick_first_nonblank_runtime_then_compiled() {
    let runtime = fake_source(&[
        ("STARDUST_HYPERDX_ENDPOINT", "  "),
        ("STARDUST_HYPERDX_API_KEY", "runtime-key"),
    ]);
    let compiled = fake_source(&[
        ("STARDUST_HYPERDX_ENDPOINT", "https://compiled.example"),
        ("STARDUST_HYPERDX_API_KEY", "compiled-key"),
    ]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(
        cfg.hyperdx_endpoint.as_deref(),
        Some("https://compiled.example")
    );
    assert_eq!(cfg.hyperdx_api_key.as_deref(), Some("runtime-key"));
}

#[test]
fn from_sources_dsn_runtime_alias_beats_compiled_primary() {
    let runtime = fake_source(&[("STARDUST_SENTRY_DSN", "rt-alias")]);
    let compiled = fake_source(&[
        ("STARDUST_RUSTRAK_DSN", "ct-primary"),
        ("STARDUST_SENTRY_DSN", "ct-alias"),
    ]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(cfg.rustrak_dsn.as_deref(), Some("rt-alias"));

    let runtime = fake_source(&[
        ("STARDUST_RUSTRAK_DSN", "rt-primary"),
        ("STARDUST_SENTRY_DSN", "rt-alias"),
    ]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(cfg.rustrak_dsn.as_deref(), Some("rt-primary"));
}

#[test]
fn from_sources_empty_sources_give_defaults() {
    let runtime = fake_source(&[]);
    let compiled = fake_source(&[]);
    let cfg = TelemetryConfig::from_sources(&runtime, &compiled);
    assert_eq!(cfg, TelemetryConfig::default());
}
