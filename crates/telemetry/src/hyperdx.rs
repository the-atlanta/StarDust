//! HyperDX reporter: OpenTelemetry Logs SDK over OTLP/HTTP JSON.
//!
//! The exporter endpoint is normalized to end with `/v1/logs`; the API key
//! is sent verbatim as the `authorization` header (no `Bearer` prefix).

use std::collections::HashMap;
use std::error::Error;
use std::time::Duration;

use opentelemetry::logs::{LogRecord, Logger, LoggerProvider, Severity};
use opentelemetry_otlp::{LogExporter, Protocol, WithExportConfig, WithHttpConfig};
use opentelemetry_sdk::logs::{SdkLogger, SdkLoggerProvider};
use opentelemetry_sdk::Resource;

use crate::reporter::{extract_error, Level, Reporter};

/// Default per-request timeout for the OTLP exporter.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// Ensure the exporter endpoint ends with exactly one `/v1/logs`:
/// repeated trailing `/v1/logs` suffixes collapse to one, a missing
/// suffix is appended. Endpoints carrying a query string are left
/// untouched (never appended to).
pub(crate) fn normalize_endpoint(endpoint: &str) -> String {
    let trimmed = endpoint.trim().trim_end_matches('/');
    if trimmed.contains('?') {
        return trimmed.to_string();
    }
    let mut base = trimmed;
    while let Some(stripped) = base.strip_suffix("/v1/logs") {
        base = stripped.trim_end_matches('/');
    }
    format!("{base}/v1/logs")
}

/// Map a [`Level`] to the OTLP severity number (Trace=1 .. Error=17).
fn severity(level: Level) -> Severity {
    match level {
        Level::Trace => Severity::Trace,
        Level::Debug => Severity::Debug,
        Level::Info => Severity::Info,
        Level::Warn => Severity::Warn,
        Level::Error => Severity::Error,
    }
}

/// Reporter posting OTLP/HTTP JSON log records to HyperDX.
pub struct HyperDxReporter {
    provider: SdkLoggerProvider,
    logger: SdkLogger,
    component: &'static str,
}

impl HyperDxReporter {
    /// Build a reporter for `endpoint` (with or without `/v1/logs` suffix).
    /// Returns `None` if the exporter cannot be built.
    pub fn new(endpoint: &str, api_key: &str, component: &'static str) -> Option<Self> {
        Self::with_timeout(endpoint, api_key, component, DEFAULT_TIMEOUT)
    }

    pub fn with_timeout(
        endpoint: &str,
        api_key: &str,
        component: &'static str,
        timeout: Duration,
    ) -> Option<Self> {
        let mut headers = HashMap::new();
        headers.insert("authorization".to_string(), api_key.to_string());
        let exporter: LogExporter = LogExporter::builder()
            .with_http()
            .with_endpoint(normalize_endpoint(endpoint))
            .with_headers(headers)
            .with_protocol(Protocol::HttpJson)
            .with_timeout(timeout)
            .build()
            .ok()?;
        let provider = SdkLoggerProvider::builder()
            .with_simple_exporter(exporter)
            .with_resource(Resource::builder().with_service_name(component).build())
            .build();
        let logger = provider.logger(component);
        Some(Self {
            provider,
            logger,
            component,
        })
    }

    fn emit(
        &self,
        level: Level,
        target: &str,
        body: String,
        attributes: Vec<(&'static str, String)>,
    ) {
        let severity = severity(level);
        let mut record = self.logger.create_log_record();
        record.set_severity_number(severity);
        record.set_severity_text(severity.name());
        record.set_target(target.to_string());
        record.set_body(body.into());
        record.add_attribute("target", target.to_string());
        record.add_attribute("component", self.component.to_string());
        for (key, value) in attributes {
            record.add_attribute(key, value);
        }
        self.logger.emit(record);
    }
}

impl Reporter for HyperDxReporter {
    fn capture_error(&self, error: &(dyn Error + Send + Sync), context: &str) {
        // Chain + backtrace come from the call site (stored in the queued
        // event) or are derived/captured here for direct reporter calls.
        // The exception record uses the outermost (newest) error.
        let (chain, backtrace) = extract_error(error);
        let (ty, message) = match chain.last() {
            Some(newest) => (newest.ty.clone(), newest.message.clone()),
            None => ("Error".to_string(), error.to_string()),
        };
        self.emit(
            Level::Error,
            context,
            message.clone(),
            vec![
                ("exception.type", ty),
                ("exception.message", message.clone()),
                ("exception.stacktrace", backtrace),
                ("context", context.to_string()),
            ],
        );
        // Plain duplicate ERROR record so the message also shows as a log.
        self.emit(Level::Error, context, message, Vec::new());
    }

    fn capture_message(&self, level: Level, target: &str, message: &str) {
        self.emit(level, target, message.to_string(), Vec::new());
    }

    fn flush(&self, _timeout: Duration) {
        // SimpleLogProcessor exports synchronously on emit; force_flush is
        // kept for symmetry with streaming processors.
        let _ = self.provider.force_flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_endpoint_appends_and_strips() {
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318"),
            "http://127.0.0.1:4318/v1/logs"
        );
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318/"),
            "http://127.0.0.1:4318/v1/logs"
        );
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318/v1/logs"),
            "http://127.0.0.1:4318/v1/logs"
        );
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318/v1/logs/"),
            "http://127.0.0.1:4318/v1/logs"
        );
    }

    #[test]
    fn normalize_endpoint_collapses_repeated_suffixes() {
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318/v1/logs/v1/logs"),
            "http://127.0.0.1:4318/v1/logs"
        );
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318/v1/logs/v1/logs/"),
            "http://127.0.0.1:4318/v1/logs"
        );
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318/v1/logs/v1/logs/v1/logs"),
            "http://127.0.0.1:4318/v1/logs"
        );
    }

    #[test]
    fn normalize_endpoint_leaves_query_bearing_endpoints_untouched() {
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318?token=abc"),
            "http://127.0.0.1:4318?token=abc"
        );
        assert_eq!(
            normalize_endpoint("http://127.0.0.1:4318/v1/logs?token=abc"),
            "http://127.0.0.1:4318/v1/logs?token=abc"
        );
    }

    #[test]
    fn severity_numbers_match_otlp_scale() {
        assert_eq!(severity(Level::Trace) as i32, 1);
        assert_eq!(severity(Level::Debug) as i32, 5);
        assert_eq!(severity(Level::Info) as i32, 9);
        assert_eq!(severity(Level::Warn) as i32, 13);
        assert_eq!(severity(Level::Error) as i32, 17);
    }
}
