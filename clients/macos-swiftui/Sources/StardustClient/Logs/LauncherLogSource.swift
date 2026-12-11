/// The process that produced a log line.
public enum LauncherLogSource: String, CaseIterable, Codable, Sendable, Hashable {
    /// Lines written by the running game.
    case game

    /// Lines written by the core daemon (incl. its installer/sync).
    case core
    /// Lines written by the launcher UI itself (client-side).
    case launcher
    /// Lines written by the client's gRPC protocol layer.
    case `protocol`
}
