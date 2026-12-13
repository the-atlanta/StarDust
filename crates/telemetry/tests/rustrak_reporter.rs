#![cfg(feature = "rustrak")]

mod common;

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use stardust_telemetry::reporter::Reporter;
use stardust_telemetry::rustrak::RustrakReporter;
use stardust_telemetry::LogLevel;

#[derive(Debug)]
struct BoomError;

impl fmt::Display for BoomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "boom: something failed")
    }
}

impl std::error::Error for BoomError {}

/// Parse the event payload JSON out of a Sentry envelope body
/// (envelope header line, item header line, item payload).
fn envelope_payload(body: &str) -> Value {
    let mut lines = body.lines();
    let _envelope_header = lines.next().expect("envelope header line");
    let item_header = lines.next().expect("item header line");
    assert!(
        item_header.contains("\"event\""),
        "item header announces an event item: {item_header}"
    );
    let payload = lines.next().expect("item payload line");
    serde_json::from_str(payload).expect("event payload is valid JSON")
}

/// Deterministic flush-ordering check (no polling, no grace): the mock
/// records each fully-read request into shared state BEFORE writing its
/// 200 response. Sentry's `flush` returns only after the transport
/// thread has received that response, so by happens-before (push →
/// response write → client receipt → flush return) the envelope must
/// ALREADY be in `received()` when `flush` returns. A single immediate
/// snapshot assertion therefore proves the ordering.
fn received_with(mock: &common::MockServer, needle: &str) -> common::CapturedRequest {
    mock.received()
        .into_iter()
        .find(|req| req.body.contains(needle))
        .unwrap_or_else(|| panic!("envelope containing {needle:?} already recorded after flush"))
}

#[test]
fn rustrak_reporter_posts_envelope() {
    let mock = common::MockServer::start();
    let dsn = format!("http://publickey@127.0.0.1:{}/1", mock.port);
    let reporter = RustrakReporter::new(&dsn, "test-component").expect("rustrak reporter builds");

    reporter.capture_error(&BoomError, "test-context");
    reporter.flush(Duration::from_secs(2));

    // Flush ordering proof (deterministic, zero-grace): flush returns
    // only after the transport received the mock's 200, and the mock
    // records requests before responding — so the envelope must already
    // be in server-side state right now, with no waiting loop.
    let req = received_with(&mock, "boom: something failed");
    assert_eq!(req.method, "POST");
    assert!(
        req.path.contains("/api/1/envelope/"),
        "path must contain /api/1/envelope/, got {}",
        req.path
    );
    let auth = req.header("x-sentry-auth").unwrap_or_default();
    assert!(
        auth.contains("publickey"),
        "x-sentry-auth must contain the DSN public key, got {auth:?}"
    );

    let payload = envelope_payload(&req.body);
    let exc = &payload["exception"]["values"][0];
    assert_eq!(exc["type"], "BoomError");
    assert_eq!(exc["value"], "boom: something failed");
    let frames = exc["stacktrace"]["frames"]
        .as_array()
        .expect("exception stacktrace frames present");
    assert!(!frames.is_empty(), "stacktrace frames non-empty");
    assert_eq!(payload["tags"]["context"], "test-context");
    assert_eq!(payload["tags"]["component"], "test-component");
    let release = payload["release"]
        .as_str()
        .expect("release present in event payload");
    assert!(
        release.starts_with("test-component@"),
        "release is component@version, got {release:?}"
    );
    let environment = payload["environment"]
        .as_str()
        .expect("environment present in event payload");
    assert!(!environment.is_empty());

    // capture_message envelope at info level (same zero-grace proof).
    reporter.capture_message(LogLevel::Info, "test-target", "hello-info-message");
    reporter.flush(Duration::from_secs(2));
    let msg_req = received_with(&mock, "hello-info-message");
    let msg_payload = envelope_payload(&msg_req.body);
    assert_eq!(msg_payload["level"], "info");
}

#[test]
fn rustrak_reporter_concurrent_capture_message_all_arrive() {
    // Regression: one reporter shared across threads. Capture must build
    // a per-call hub (shared-hub with_scope across threads can panic in
    // sentry-core 0.49); every message must arrive, no panics.
    let mock = common::MockServer::start();
    let dsn = format!("http://publickey@127.0.0.1:{}/1", mock.port);
    let reporter = Arc::new(RustrakReporter::new(&dsn, "test-component").expect("reporter builds"));

    let mut handles = Vec::new();
    for t in 0..8 {
        let reporter = reporter.clone();
        handles.push(std::thread::spawn(move || {
            for i in 0..2 {
                reporter.capture_message(LogLevel::Info, "conc", &format!("conc-marker-{t}-{i}"));
            }
        }));
    }
    for handle in handles {
        handle.join().expect("capture thread must not panic");
    }
    reporter.flush(Duration::from_secs(3));

    let expected: HashSet<String> = (0..8)
        .flat_map(|t| (0..2).map(move |i| format!("conc-marker-{t}-{i}")))
        .collect();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen: HashSet<String> = HashSet::new();
    while !expected.iter().all(|marker| seen.contains(marker)) {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .unwrap_or(Duration::ZERO);
        assert!(
            !remaining.is_zero(),
            "missing markers: {:?}",
            expected.difference(&seen).collect::<Vec<_>>()
        );
        let req = mock
            .poll_for(remaining)
            .expect("envelope arrives within budget");
        for marker in &expected {
            if req.body.contains(marker.as_str()) {
                seen.insert(marker.clone());
            }
        }
    }
    assert_eq!(seen, expected, "all 16 concurrent messages arrived");
}
