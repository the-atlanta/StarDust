//! Testable sink for manager/probe log lines (backend switches, the
//! initial both-dead warning, dispatcher warnings). Production default
//! is `eprintln!`; tests may install a capturing sink exactly once per
//! process via [`set_log_line_sink`] (first install wins).

use std::sync::{Arc, OnceLock};

/// A log-line consumer: called with one complete line (no newline).
pub type LogLineSink = Arc<dyn Fn(&str) + Send + Sync>;

static SINK: OnceLock<LogLineSink> = OnceLock::new();

/// Install a custom log-line sink. Production paths never call this, so
/// the default `eprintln!` behavior is kept unless a test opts in.
/// Installing more than once is a no-op (first sink wins).
pub fn set_log_line_sink(sink: LogLineSink) {
    let _ = SINK.set(sink);
}

/// Emit one manager/probe log line through the installed sink, or to
/// stderr when no sink has been installed.
pub(crate) fn log_line(line: &str) {
    match SINK.get() {
        Some(sink) => sink(line),
        None => eprintln!("{line}"),
    }
}
