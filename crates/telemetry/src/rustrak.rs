//! Rustrak reporter: Sentry protocol over an owned [`sentry::Hub`]
//! instance (no process-global `sentry::init`).

use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use sentry::protocol::{Event, Exception, Level as SentryLevel};

use crate::reporter::{captured_backtrace, first_line_truncated, Level, Reporter};

/// `exception.type` cap (chars).
const TYPE_MAX_CHARS: usize = 128;
/// Captured backtrace text cap (chars) before parsing into frames.
const STACKTRACE_MAX_CHARS: usize = 8192;

/// Reporter posting Sentry-protocol envelopes to a Rustrak DSN.
pub struct RustrakReporter {
    hub: Arc<sentry::Hub>,
    client: Arc<sentry::Client>,
    component: &'static str,
}

impl RustrakReporter {
    /// Build a reporter bound to `dsn`. Returns `None` if the DSN is invalid.
    pub fn new(dsn: &str, component: &'static str) -> Option<Self> {
        let parsed: sentry::types::Dsn = dsn.parse().ok()?;
        let mut options = sentry::ClientOptions::default();
        options.dsn = Some(parsed);
        options.release = Some(format!("{component}@{}", env!("CARGO_PKG_VERSION")).into());
        options.environment = Some(
            if cfg!(debug_assertions) {
                "dev"
            } else {
                "production"
            }
            .into(),
        );
        options.send_default_pii = false;
        options.attach_stacktrace = false;
        // Manual clients get no transport from ClientOptions::default();
        // apply_defaults installs the default transport factory. Default
        // integrations stay off so the PanicIntegration does not register a
        // second, global-hub panic hook next to the manager's own hook.
        options.default_integrations = false;
        let options = sentry::apply_defaults(options);
        let client = Arc::new(sentry::Client::with_options(options));
        let hub = Arc::new(sentry::Hub::new(
            Some(client.clone()),
            Arc::new(sentry::Scope::default()),
        ));
        Some(Self {
            hub,
            client,
            component,
        })
    }
}

fn sentry_level(level: Level) -> SentryLevel {
    match level {
        Level::Trace | Level::Debug => SentryLevel::Debug,
        Level::Info => SentryLevel::Info,
        Level::Warn => SentryLevel::Warning,
        Level::Error => SentryLevel::Error,
    }
}

impl Reporter for RustrakReporter {
    fn capture_error(&self, error: &(dyn Error + Send + Sync), context: &str) {
        let ty = first_line_truncated(&format!("{error:?}"), TYPE_MAX_CHARS);
        let backtrace = captured_backtrace(STACKTRACE_MAX_CHARS);
        let stacktrace = sentry::integrations::backtrace::parse_stacktrace(&backtrace);
        let event = Event {
            level: SentryLevel::Error,
            exception: vec![Exception {
                ty,
                value: Some(error.to_string()),
                stacktrace,
                ..Default::default()
            }]
            .into(),
            ..Default::default()
        };
        let component = self.component;
        self.hub.with_scope(
            |scope| {
                scope.set_tag("context", context.to_string());
                scope.set_tag("component", component.to_string());
                scope.set_level(Some(SentryLevel::Error));
            },
            || {
                self.hub.capture_event(event);
            },
        );
    }

    fn capture_message(&self, level: Level, target: &str, message: &str) {
        let sentry_level = sentry_level(level);
        let component = self.component;
        self.hub.with_scope(
            |scope| {
                scope.set_tag("target", target.to_string());
                scope.set_tag("component", component.to_string());
                scope.set_level(Some(sentry_level));
            },
            || {
                self.hub.capture_message(message, sentry_level);
            },
        );
    }

    fn flush(&self, timeout: Duration) {
        self.client.flush(Some(timeout));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_mapping_matches_core_convention() {
        assert_eq!(sentry_level(Level::Trace), SentryLevel::Debug);
        assert_eq!(sentry_level(Level::Debug), SentryLevel::Debug);
        assert_eq!(sentry_level(Level::Info), SentryLevel::Info);
        assert_eq!(sentry_level(Level::Warn), SentryLevel::Warning);
        assert_eq!(sentry_level(Level::Error), SentryLevel::Error);
    }

    #[test]
    fn invalid_dsn_is_rejected() {
        assert!(RustrakReporter::new("not a dsn", "test").is_none());
    }
}
