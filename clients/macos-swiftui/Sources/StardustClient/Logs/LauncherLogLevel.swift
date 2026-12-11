/// The severity of a log line.
///
/// The cases are ordered from most to least severe, which is also the order
/// ``LogQuery`` uses when it sorts by level.
public enum LauncherLogLevel: String, CaseIterable, Codable, Sendable, Hashable {
    /// A failure that interrupted work.
    case error
    /// A problem that did not interrupt work.
    case warn
    /// Routine progress information.
    case info
    /// Diagnostic detail for developers.
    case debug
    /// Fine-grained tracing.
    case trace
    /// A line whose level could not be parsed.
    case unknown
}
