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

/// `exception.type` cap (chars).
pub(crate) const TYPE_MAX_CHARS: usize = 128;
/// Backtrace text cap (chars), applied at a line boundary.
pub(crate) const STACKTRACE_MAX_CHARS: usize = 8192;

/// One error in a `source()` chain: derived type name + Display message.
#[derive(Clone, Debug)]
pub(crate) struct ErrorInfo {
    pub ty: String,
    pub message: String,
}

/// Type name for one error: first token of its Debug rendering before
/// space / `(` / `{`, truncated; `"Error"` when the Debug output is empty.
pub(crate) fn error_type_token(debug: &str) -> String {
    let end = debug.find([' ', '(', '{']).unwrap_or(debug.len());
    let token = debug[..end].trim();
    if token.is_empty() {
        "Error".to_string()
    } else {
        truncate_chars(token, TYPE_MAX_CHARS)
    }
}

/// Walk `error.source()` collecting per-error type/message, oldest first
/// (innermost cause first, outermost/newest last).
pub(crate) fn error_chain(error: &(dyn Error + Send + Sync)) -> Vec<ErrorInfo> {
    // No type annotation on `current`: `source()` yields
    // `&(dyn Error + 'static)` refs tied to the borrow, which infers
    // cleanly; annotating would force the first coercion to 'static.
    let mut chain = vec![ErrorInfo {
        ty: error_type_token(&format!("{error:?}")),
        message: error.to_string(),
    }];
    let mut current = error.source();
    while let Some(err) = current {
        chain.push(ErrorInfo {
            ty: error_type_token(&format!("{err:?}")),
            message: err.to_string(),
        });
        current = err.source();
    }
    chain.reverse();
    chain
}

/// Truncate to at most `max` chars, cut back to the last newline so a
/// backtrace is never split mid-line.
pub(crate) fn truncate_line_boundary(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let truncated = truncate_chars(text, max);
    match truncated.rfind('\n') {
        Some(idx) => truncated[..idx].to_string(),
        None => truncated,
    }
}

/// Capture the current backtrace as text (line-boundary truncated).
pub(crate) fn captured_backtrace_text() -> String {
    truncate_line_boundary(
        &std::backtrace::Backtrace::force_capture().to_string(),
        STACKTRACE_MAX_CHARS,
    )
}

/// Extract the exception chain + backtrace for a reporter call. For
/// queued events the dispatcher hands the backtrace captured at the
/// original call site over via a thread-local (see `queue`), and the
/// chain is reproduced by walking the rebuilt error's `source()` chain —
/// neither is re-derived from scratch. Live errors use the walk plus a
/// fresh backtrace capture.
#[cfg(any(feature = "hyperdx", feature = "rustrak"))]
pub(crate) fn extract_error(error: &(dyn Error + Send + Sync)) -> (Vec<ErrorInfo>, String) {
    let chain = error_chain(error);
    match crate::queue::take_pending_backtrace() {
        Some(backtrace) => (chain, backtrace),
        None => (chain, captured_backtrace_text()),
    }
}

/// Truncate to at most `max` chars without splitting a UTF-8 boundary.
pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;

    #[derive(Debug)]
    struct InnerError;

    impl fmt::Display for InnerError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "inner failed")
        }
    }

    impl Error for InnerError {}

    #[derive(Debug)]
    struct OuterError {
        source: InnerError,
    }

    impl fmt::Display for OuterError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "outer failed")
        }
    }

    impl Error for OuterError {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            Some(&self.source)
        }
    }

    #[derive(Debug)]
    #[allow(dead_code)]
    struct TupleError(String);

    impl fmt::Display for TupleError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{}", self.0)
        }
    }

    impl Error for TupleError {}

    struct EmptyDebugError;

    impl fmt::Debug for EmptyDebugError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "")
        }
    }

    impl fmt::Display for EmptyDebugError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "empty debug")
        }
    }

    impl Error for EmptyDebugError {}

    #[test]
    fn error_type_token_takes_first_token() {
        assert_eq!(error_type_token("BoomError"), "BoomError");
        assert_eq!(error_type_token("OuterError { source: .. }"), "OuterError");
        assert_eq!(
            error_type_token("WrapError(\"payload leaked\")"),
            "WrapError"
        );
        assert_eq!(
            error_type_token("ParseIntError { kind: InvalidDigit }"),
            "ParseIntError"
        );
        assert_eq!(error_type_token(""), "Error");
        assert_eq!(error_type_token("   "), "Error");
    }

    #[test]
    fn error_chain_is_oldest_first_with_type_and_message() {
        let outer = OuterError { source: InnerError };
        let chain = error_chain(&outer);
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[0].ty, "InnerError");
        assert_eq!(chain[0].message, "inner failed");
        assert_eq!(chain[1].ty, "OuterError");
        assert_eq!(chain[1].message, "outer failed");
    }

    #[test]
    fn error_chain_single_and_tuple_and_empty_debug() {
        let tuple = TupleError("secret payload".to_string());
        let chain = error_chain(&tuple);
        assert_eq!(chain.len(), 1);
        assert_eq!(chain[0].ty, "TupleError");
        assert_eq!(chain[0].message, "secret payload");

        let empty = EmptyDebugError;
        let chain = error_chain(&empty);
        assert_eq!(chain[0].ty, "Error");
    }

    #[test]
    fn truncate_line_boundary_cuts_at_newline() {
        let text = "line1\nline2\nline3\nline4";
        assert_eq!(truncate_line_boundary(text, 12), "line1\nline2");
        assert_eq!(truncate_line_boundary(text, 100), text);
        assert_eq!(truncate_line_boundary("abcdefghij", 4), "abcd");
    }

    #[test]
    fn truncate_chars_respects_utf8_boundaries() {
        assert_eq!(truncate_chars("héllo", 2), "hé");
        assert_eq!(truncate_chars("abc", 10), "abc");
    }
}
