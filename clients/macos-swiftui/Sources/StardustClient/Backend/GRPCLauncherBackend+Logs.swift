import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// Log snapshot: SubscribeLogs is a follow stream that never ends, so the
/// client has to decide when the replayed ring buffer is complete.
extension GRPCLauncherBackend {

    /// Silence after which the replay is considered complete.
    private static let logIdleGap: Duration = .milliseconds(400)
    /// Upper bound for a core that logs continuously.
    private static let logCollectLimit: Duration = .seconds(2)

    public func logs() async throws -> [LauncherLogEntry] {
        // Empty request: all sources/levels, cursor 0 replays the core
        // ring buffer, then streams live entries.
        try await withClient(rpc: "logs.subscribe", logSuccess: false) { client, options in
            try await Stardust_Core_V1_LogService.Client(wrapping: client)
                .subscribeLogs(request: .init(message: .init()), options: options) { response in
                    // Rejected calls (bad status) must still surface.
                    _ = try response.accepted.get()
                    let buffer = LogSnapshotBuffer()
                    try await withThrowingTaskGroup(of: Void.self) { group in
                        group.addTask {
                            for try await entry in response.messages {
                                buffer.append(Self.mapLogEntry(entry))
                            }
                        }
                        group.addTask {
                            let started = ContinuousClock.now
                            while ContinuousClock.now - started < Self.logCollectLimit,
                                  ContinuousClock.now - buffer.lastAppend < Self.logIdleGap {
                                try await Task.sleep(for: .milliseconds(50))
                            }
                        }
                        // First to finish (stream end or quiet) wins.
                        try await group.next()
                        group.cancelAll()
                    }
                    try Task.checkCancellation()
                    return buffer.entries
                }
        }
    }
}

/// Entries collected so far, shared between the reader and the idle timer.
final class LogSnapshotBuffer: @unchecked Sendable {
    private let lock = NSLock()
    private var storage: [LauncherLogEntry] = []
    private var last = ContinuousClock.now

    var entries: [LauncherLogEntry] { lock.withLock { storage } }
    var lastAppend: ContinuousClock.Instant { lock.withLock { last } }

    func append(_ entry: LauncherLogEntry) {
        lock.withLock {
            storage.append(entry)
            last = .now
        }
    }
}
