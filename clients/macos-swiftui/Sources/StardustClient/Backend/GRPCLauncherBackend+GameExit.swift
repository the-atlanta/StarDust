import Foundation

/// Watches the game the core is running (`GetGameState`) and, after a
/// crash, reads the report the core published into its game log.
extension GRPCLauncherBackend {

    public func awaitGameExit() async throws -> String? {
        var state = try await fetchGameState().state
        while state == "running" {
            try await Task.sleep(for: .seconds(3))
            state = try await fetchGameState().state
        }
        guard state == "crashed" else { return nil }
        let report = try await logs().filter { $0.source == .game && $0.target == "crash-report" }
        return Self.crashSummary(report.map(\.message))
    }

    /// The report's own "Description:" line and the exception under it.
    static func crashSummary(_ lines: [String]) -> String {
        guard let start = lines.lastIndex(where: { $0.hasPrefix("Description:") }) else {
            return lines.first { !$0.isEmpty } ?? ""
        }
        return lines[start...].filter { !$0.isEmpty }.prefix(2).joined(separator: "\n")
    }
}
