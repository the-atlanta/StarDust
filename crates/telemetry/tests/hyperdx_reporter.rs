#![cfg(feature = "hyperdx")]

mod common;

use std::fmt;
use std::time::Duration;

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

#[test]
fn hyperdx_reporter_posts_otlp_log_with_authorization() {
    let mock = common::MockServer::start();
    let endpoint = format!("http://127.0.0.1:{}/v1/logs", mock.port);
    let reporter = HyperDxReporter::new(&endpoint, "test-api-key-123", "test-component")
        .expect("hyperdx reporter builds");

    reporter.capture_error(&BoomError, "test-context");
    reporter.flush(Duration::from_secs(2));

    let req = mock.wait_for(Duration::from_secs(5));
    assert_eq!(req.method, "POST");
    assert!(
        req.path.contains("/v1/logs"),
        "path must contain /v1/logs, got {}",
        req.path
    );
    assert_eq!(
        req.header("authorization"),
        Some("test-api-key-123"),
        "authorization header must equal the api key verbatim"
    );
    assert!(
        req.body.contains("boom: something failed"),
        "body must contain the error message, got: {}",
        req.body
    );
    assert!(
        req.body.contains("exception.message"),
        "body must contain exception.message attribute, got: {}",
        req.body
    );
}
