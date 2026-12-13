#![cfg(feature = "hyperdx")]

mod common;

use std::fmt;
use std::time::Duration;

use serde_json::Value;

use stardust_telemetry::hyperdx::HyperDxReporter;
use stardust_telemetry::reporter::Reporter;

#[derive(Debug)]
struct BoomError;

impl fmt::Display for BoomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "boom: something failed")
    }
}

impl std::error::Error for BoomError {}

/// All log records in an OTLP/HTTP JSON payload.
fn records(body: &str) -> Vec<Value> {
    let root: Value = serde_json::from_str(body).expect("OTLP body is valid JSON");
    let mut out = Vec::new();
    if let Some(resource_logs) = root["resourceLogs"].as_array() {
        for rl in resource_logs {
            if let Some(scope_logs) = rl["scopeLogs"].as_array() {
                for sl in scope_logs {
                    if let Some(recs) = sl["logRecords"].as_array() {
                        out.extend(recs.iter().cloned());
                    }
                }
            }
        }
    }
    out
}

fn attr_string(record: &Value, key: &str) -> Option<String> {
    record["attributes"]
        .as_array()?
        .iter()
        .find(|a| a["key"] == key)
        .and_then(|a| a["value"]["stringValue"].as_str())
        .map(str::to_string)
}

#[test]
fn hyperdx_reporter_posts_otlp_log_with_authorization() {
    let mock = common::MockServer::start();
    // Endpoint given WITHOUT the /v1/logs suffix: normalization must add it.
    let endpoint = format!("http://127.0.0.1:{}", mock.port);
    let reporter = HyperDxReporter::new(&endpoint, "test-api-key-123", "test-component")
        .expect("hyperdx reporter builds");

    reporter.capture_error(&BoomError, "test-context");
    reporter.flush(Duration::from_secs(2));

    // capture_error emits two records (exception + plain duplicate); with
    // the simple processor each is its own POST. Collect both (bounded).
    let first = mock.wait_for(Duration::from_secs(5));
    let second = mock.wait_for(Duration::from_secs(5));
    let (exception_req, duplicate_req) = if first.body.contains("exception.message") {
        (first, second)
    } else {
        (second, first)
    };

    for req in [&exception_req, &duplicate_req] {
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/v1/logs", "exact path after normalization");
        assert_eq!(
            req.header("authorization"),
            Some("test-api-key-123"),
            "authorization header must equal the api key verbatim"
        );
        let content_type = req.header("content-type").unwrap_or_default();
        assert!(
            content_type.to_ascii_lowercase().contains("json"),
            "Content-Type must contain json, got {content_type:?}"
        );
    }

    // Exception record: severity 17 (ERROR) + structured attributes.
    let recs = records(&exception_req.body);
    let exc = recs
        .iter()
        .find(|r| attr_string(r, "exception.message").is_some())
        .expect("exception record present in OTLP payload");
    assert_eq!(exc["severityNumber"], 17, "ERROR severity number");
    assert_eq!(
        attr_string(exc, "exception.type").as_deref(),
        Some("BoomError")
    );
    assert_eq!(
        attr_string(exc, "exception.message").as_deref(),
        Some("boom: something failed")
    );
    let stacktrace =
        attr_string(exc, "exception.stacktrace").expect("exception.stacktrace attribute present");
    assert!(!stacktrace.is_empty(), "stacktrace attribute not empty");
    assert_eq!(
        attr_string(exc, "component").as_deref(),
        Some("test-component")
    );

    // Duplicate plain ERROR record with the same message as body.
    let dup_recs = records(&duplicate_req.body);
    let dup = dup_recs
        .iter()
        .find(|r| r["body"]["stringValue"].as_str() == Some("boom: something failed"))
        .expect("duplicate record body is the error message");
    assert_eq!(dup["severityNumber"], 17, "duplicate is ERROR severity");
    assert!(
        attr_string(dup, "exception.message").is_none(),
        "duplicate is a plain record without exception attributes"
    );
}
