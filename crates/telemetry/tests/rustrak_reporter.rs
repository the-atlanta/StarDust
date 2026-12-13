#![cfg(feature = "rustrak")]

mod common;

use std::fmt;
use std::time::Duration;

use stardust_telemetry::reporter::Reporter;
use stardust_telemetry::rustrak::RustrakReporter;

#[derive(Debug)]
struct BoomError;

impl fmt::Display for BoomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "boom: something failed")
    }
}

impl std::error::Error for BoomError {}

#[test]
fn rustrak_reporter_posts_envelope() {
    let mock = common::MockServer::start();
    let dsn = format!("http://publickey@127.0.0.1:{}/1", mock.port);
    let reporter = RustrakReporter::new(&dsn, "test-component").expect("rustrak reporter builds");

    reporter.capture_error(&BoomError, "test-context");
    reporter.flush(Duration::from_secs(2));

    let req = mock.wait_for(Duration::from_secs(5));
    assert_eq!(req.method, "POST");
    assert!(
        req.path.contains("/envelope"),
        "path must contain /envelope, got {}",
        req.path
    );
    assert!(
        req.body.contains("boom: something failed"),
        "body must contain the error message, got: {}",
        req.body
    );
}
