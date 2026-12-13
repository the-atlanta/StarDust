//! Backend reporter abstraction shared by the HyperDX and Rustrak reporters.

use std::error::Error;
use std::time::Duration;

use crate::config::LogLevel;

/// Log level alias used by the reporter trait.
pub type Level = LogLevel;

/// A telemetry backend that can receive errors and log messages.
pub trait Reporter: Send + Sync {
    fn capture_error(&self, error: &(dyn Error + Send + Sync), context: &str);
    fn capture_message(&self, level: Level, target: &str, message: &str);
    fn flush(&self, timeout: Duration);
}

/// First line of `text`, truncated to at most `max` chars.
pub(crate) fn first_line_truncated(text: &str, max: usize) -> String {
    truncate_chars(text.lines().next().unwrap_or_default(), max)
}

/// Truncate to at most `max` chars without splitting a UTF-8 boundary.
pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

/// Capture the current backtrace as text, truncated to `max` chars.
#[cfg(any(feature = "hyperdx", feature = "rustrak"))]
pub(crate) fn captured_backtrace(max: usize) -> String {
    truncate_chars(&std::backtrace::Backtrace::force_capture().to_string(), max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_line_truncated_takes_first_line_and_caps_chars() {
        assert_eq!(first_line_truncated("one\ntwo", 128), "one");
        assert_eq!(first_line_truncated("abcdef", 3), "abc");
        assert_eq!(first_line_truncated("", 128), "");
    }

    #[test]
    fn truncate_chars_respects_utf8_boundaries() {
        assert_eq!(truncate_chars("héllo", 2), "hé");
        assert_eq!(truncate_chars("abc", 10), "abc");
    }
}
