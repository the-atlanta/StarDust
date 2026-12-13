//! Rustrak reporter: Sentry protocol over a shared client. Only the
//! `Arc<sentry::Client>` is shared; every capture builds a fresh
//! `sentry::Hub` for that call (a hub shared across threads via
//! `with_scope` can panic — e.g. ScopeGuard drop order — in sentry-core
//! 0.49). No process-global `sentry::init` is used.

use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use sentry::protocol::{Event, Exception, Level as SentryLevel};

use crate::reporter::{
    extract_error, truncate_line_boundary, Level, Reporter, STACKTRACE_MAX_CHARS,
};

/// Reporter posting Sentry-protocol envelopes to a Rustrak DSN.
pub struct RustrakReporter {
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
        Some(Self { client, component })
    }

    /// A fresh hub for one capture call on the current thread.
    fn fresh_hub(&self) -> sentry::Hub {
        sentry::Hub::new(
            Some(self.client.clone()),
            Arc::new(sentry::Scope::default()),
        )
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
        // Chain (oldest→newest) + backtrace are captured at the call site
        // for queued events; derived here for direct reporter calls.
        let (chain, backtrace) = extract_error(error);
        let truncated = truncate_line_boundary(&backtrace, STACKTRACE_MAX_CHARS);
        let stacktrace = sentry::integrations::backtrace::parse_stacktrace(&truncated);
        let newest_idx = chain.len().saturating_sub(1);
        let exceptions: Vec<Exception> = chain
            .iter()
            .enumerate()
            .map(|(idx, info)| Exception {
                ty: info.ty.clone(),
                value: Some(info.message.clone()),
                stacktrace: if idx == newest_idx {
                    stacktrace.clone()
                } else {
                    None
                },
                ..Default::default()
            })
            .collect();
        let event = Event {
            level: SentryLevel::Error,
            exception: exceptions.into(),
            ..Default::default()
        };
        let hub = self.fresh_hub();
        let component = self.component;
        hub.with_scope(
            |scope| {
                scope.set_tag("context", context.to_string());
                scope.set_tag("component", component.to_string());
                scope.set_level(Some(SentryLevel::Error));
            },
            || {
                hub.capture_event(event);
            },
        );
    }

    fn capture_message(&self, level: Level, target: &str, message: &str) {
        let sentry_level = sentry_level(level);
        let hub = self.fresh_hub();
        let component = self.component;
        hub.with_scope(
            |scope| {
                scope.set_tag("target", target.to_string());
                scope.set_tag("component", component.to_string());
                scope.set_level(Some(sentry_level));
            },
            || {
                hub.capture_message(message, sentry_level);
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
