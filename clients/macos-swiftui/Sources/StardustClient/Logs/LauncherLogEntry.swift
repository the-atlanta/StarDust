import Foundation

/// One line of launcher or game output.
///
/// The fixture and the core exchange entries as NDJSON objects with a
/// millisecond timestamp, a source, a level, a logger target and a message.
public struct LauncherLogEntry: Equatable, Decodable, Sendable, Hashable {
    /// When the line was written.
    public let timestamp: Date
    /// Which process wrote the line.
    public let source: LauncherLogSource
    /// The severity of the line.
    public let level: LauncherLogLevel
    /// The logger target, such as `stardust::render::sky`.
    public let target: String
    /// The human-readable message.
    public let message: String

    /// Creates a log entry.
    ///
    /// - Parameters:
    ///   - timestamp: When the line was written.
    ///   - source: Which process wrote the line.
    ///   - level: The severity of the line.
    ///   - target: The logger target.
    ///   - message: The human-readable message.
    public init(
        timestamp: Date,
        source: LauncherLogSource,
        level: LauncherLogLevel,
        target: String,
        message: String
    ) {
        self.timestamp = timestamp
        self.source = source
        self.level = level
        self.target = target
        self.message = message
    }

    /// The line as it appears in the log viewer.
    ///
    /// Search matches against this text, so it includes the timestamp, the
    /// source, the level and the target as well as the message.
    public var rendered: String {
        let time = timestamp.formatted(.iso8601.time(includingFractionalSeconds: true).timeSeparator(.colon))
        return "\(time) [\(source.rawValue)] \(level.rawValue.uppercased()) \(target): \(message)"
    }
}
