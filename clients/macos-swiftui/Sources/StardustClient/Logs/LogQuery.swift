import Foundation

/// A filter, search and sort description for a snapshot of log entries.
///
/// The query is a value type: views edit a copy while typing and hand it to
/// ``apply(to:)``, which can run off the main actor.
public struct LogQuery: Equatable, Sendable {
    /// The order in which matching lines are returned.
    public enum Order: Sendable, Hashable {
        /// Oldest line first; ties keep their original order.
        case time
        /// Grouped by severity, most severe first, then oldest first.
        case level
    }

    /// How the ``pattern`` is interpreted.
    public enum Mode: Sendable, Hashable {
        /// Case-insensitive literal text.
        case text
        /// A PCRE2 regular expression, with the case flags the pattern asks for.
        case pcre2
    }

    /// Keep only lines from this source, or all sources when `nil`.
    public var source: LauncherLogSource?
    /// Keep only lines with this level, or all levels when `nil`.
    public var level: LauncherLogLevel?
    /// The order of the result.
    public var order: Order
    /// How the pattern is interpreted.
    public var mode: Mode
    /// The search text; an empty pattern keeps every line.
    public var pattern: String

    /// Creates a query.
    ///
    /// - Parameters:
    ///   - source: The source to keep, or `nil` for all sources.
    ///   - level: The level to keep, or `nil` for all levels.
    ///   - order: The order of the result.
    ///   - mode: How `pattern` is interpreted.
    ///   - pattern: The search text.
    public init(
        source: LauncherLogSource? = nil,
        level: LauncherLogLevel? = nil,
        order: Order = .time,
        mode: Mode = .text,
        pattern: String = ""
    ) {
        self.source = source
        self.level = level
        self.order = order
        self.mode = mode
        self.pattern = pattern
    }

    /// Returns the entries that match the query, in the requested order.
    ///
    /// Matching runs against ``LauncherLogEntry/rendered`` so a search can
    /// target the timestamp, source, level and target as well as the message.
    /// The method checks for task cancellation periodically, so a caller can
    /// abort a search over a large log by cancelling its task.
    ///
    /// - Parameter entries: The snapshot to filter.
    /// - Returns: The matching entries.
    /// - Throws: ``LogSearchError`` when a PCRE2 pattern is invalid or exceeds
    ///   its resource budget, or `CancellationError` when the task is cancelled.
    public func apply(to entries: [LauncherLogEntry]) throws -> [LauncherLogEntry] {
        let regex: PCRE2Pattern? = if mode == .pcre2 && !pattern.isEmpty {
            try PCRE2Pattern(pattern)
        } else {
            nil
        }
        var matches: [(offset: Int, element: LauncherLogEntry)] = []
        for (index, entry) in entries.enumerated() {
            if index.isMultiple(of: 64) { try Task.checkCancellation() }
            if let source, entry.source != source { continue }
            if let level, entry.level != level { continue }
            if !pattern.isEmpty {
                let line = entry.rendered
                if let regex {
                    if try !regex.matches(line) { continue }
                } else if line.range(of: pattern, options: .caseInsensitive) == nil {
                    continue
                }
            }
            matches.append((index, entry))
        }
        let ranks = Dictionary(uniqueKeysWithValues: LauncherLogLevel.allCases.enumerated().map { ($0.element, $0.offset) })
        return matches.sorted { a, b in
            if order == .level, a.element.level != b.element.level {
                return ranks[a.element.level, default: 0] < ranks[b.element.level, default: 0]
            }
            if a.element.timestamp != b.element.timestamp { return a.element.timestamp < b.element.timestamp }
            return a.offset < b.offset
        }.map(\.element)
    }
}
