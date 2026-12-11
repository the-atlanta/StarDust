import Foundation

/// A snapshot of the game server's public status, measured by the core
/// (`DiagnosticsService.GetDiagnosticsSnapshot` → `server_status`).
///
/// Every field is individually optional: the server may switch metrics
/// off one by one, answer 403 to everyone, or be offline — absent fields
/// mean "no data", never zero. `unavailableReason` is the core's short
/// reason code when no fresh data could be served (empty when healthy).
public struct ServerStatusSnapshot: Equatable, Sendable {
    public var pingMs: Int?
    public var online: Bool?
    public var playersOnline: Int?
    public var playersMax: Int?
    public var tps: Double?
    public var mspt: Double?
    public var rssMB: Double?
    public var uptime: String?
    public var playerNames: [String]
    public var unavailableReason: String

    public init(
        pingMs: Int? = nil,
        online: Bool? = nil,
        playersOnline: Int? = nil,
        playersMax: Int? = nil,
        tps: Double? = nil,
        mspt: Double? = nil,
        rssMB: Double? = nil,
        uptime: String? = nil,
        playerNames: [String] = [],
        unavailableReason: String = ""
    ) {
        self.pingMs = pingMs
        self.online = online
        self.playersOnline = playersOnline
        self.playersMax = playersMax
        self.tps = tps
        self.mspt = mspt
        self.rssMB = rssMB
        self.uptime = uptime
        self.playerNames = playerNames
        self.unavailableReason = unavailableReason
    }
}
