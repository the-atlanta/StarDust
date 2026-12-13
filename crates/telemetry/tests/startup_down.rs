//! Separate integration test binary: exercises the process-global
//! `manager::init` exactly once with both backends down.

use std::fmt;
use std::time::{Duration, Instant};

use stardust_telemetry::{
    capture_error, capture_message, flush_current, init, BackendKind, LogLevel, TelemetryConfig,
};

#[derive(Debug)]
struct BoomError;

impl fmt::Display for BoomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "boom: startup-down probe")
    }
}

impl std::error::Error for BoomError {}

#[test]
fn both_down_starts_as_noop() {
    let config = TelemetryConfig {
        backend: BackendKind::Auto,
        hyperdx_endpoint: Some("http://127.0.0.1:1/v1/logs".to_string()),
        hyperdx_api_key: Some("test-key".to_string()),
        rustrak_dsn: Some("http://key@127.0.0.1:1/1".to_string()),
        healthcheck_timeout: Duration::from_millis(200),
        recheck_interval: Duration::from_secs(60),
        log_threshold: LogLevel::Warn,
    };

    let started = Instant::now();
    let _handle = init(config, "test-component");
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "init with dead backends must return fast, took {elapsed:?}"
    );

    // None of these may panic or block meaningfully while both backends
    // are down and the probing thread has not selected anything.
    capture_message(LogLevel::Warn, "test", "should not panic while down");
    capture_error(&BoomError, "startup-down-test");
    let flush_started = Instant::now();
    flush_current(Duration::from_millis(200));
    assert!(
        flush_started.elapsed() < Duration::from_secs(2),
        "flush_current must return quickly while down"
    );
}
