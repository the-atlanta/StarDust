import Foundation
import os

/// The launcher client's own log store: a bounded ring buffer of
/// entries written by the app itself (UI events, gRPC protocol traces,
/// core-connection state), independent of the core daemon.
///
/// This is the source of truth for the client-side sections of the log
/// viewer and keeps working when the core is unreachable. `os_log`
/// mirrors every entry for Console.app, but the UI reads only this store.
public final class ClientLogStore: @unchecked Sendable {
    /// The process-wide store used by the app and the gRPC backend.
    public static let shared = ClientLogStore()

    private let lock = NSLock()
    private var ring: [LauncherLogEntry] = []
    private let capacity: Int
    private let logger = Logger(subsystem: "com.stardust.launcher", category: "client-log")

    /// Creates a store.
    ///
    /// - Parameter capacity: Maximum retained entries (oldest drop first).
    public init(capacity: Int = 2000) {
        self.capacity = max(1, capacity)
    }

    /// Appends an entry, mirroring it to os_log.
    public func append(
        source: LauncherLogSource,
        level: LauncherLogLevel,
        target: String,
        message: String,
        timestamp: Date = Date()
    ) {
        let entry = LauncherLogEntry(
            timestamp: timestamp, source: source, level: level,
            target: target, message: message)
        append(entry)
    }

    /// Appends a prepared entry, mirroring it to os_log.
    public func append(_ entry: LauncherLogEntry) {
        lock.lock()
        ring.append(entry)
        if ring.count > capacity {
            ring.removeFirst(ring.count - capacity)
        }
        lock.unlock()
        switch entry.level {
        case .error: logger.error("\(entry.message, privacy: .public)")
        case .warn: logger.warning("\(entry.message, privacy: .public)")
        case .info: logger.info("\(entry.message, privacy: .public)")
        case .debug, .trace, .unknown: logger.debug("\(entry.message, privacy: .public)")
        }
    }

    /// A snapshot of retained entries, oldest first.
    public func entries() -> [LauncherLogEntry] {
        lock.lock()
        defer { lock.unlock() }
        return ring
    }

    /// Retained entries from one source, oldest first.
    public func entries(source: LauncherLogSource) -> [LauncherLogEntry] {
        entries().filter { $0.source == source }
    }

    /// Drops all retained entries (tests, explicit resets).
    public func removeAll() {
        lock.lock()
        defer { lock.unlock() }
        ring.removeAll()
    }
}
