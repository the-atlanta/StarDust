import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// Core-measured endpoints: the map proxy (`MapService`) and the public
/// server status (`DiagnosticsService` snapshot). The client never
/// measures ping or reaches the map upstream itself.
extension GRPCLauncherBackend {

    /// The map endpoint from the core: a local proxy URL when enabled,
    /// otherwise the core's short unavailable reason.
    public func mapEndpoint() async throws -> MapEndpoint {
        try await withClient(rpc: "map.getEndpoint") { client, options in
            let response = try await Stardust_Core_V1_MapService.Client(wrapping: client)
                .getMapEndpoint(request: .init(message: .init()), options: options)
            return Self.mapMapEndpoint(response)
        }
    }

    /// The server status snapshot measured by the core (ping is the
    /// core's own round-trip to the status endpoint).
    public func serverStatus() async throws -> ServerStatusSnapshot {
        try await withClient(rpc: "diagnostics.getSnapshot", logSuccess: false) { client, options in
            let snapshot = try await Stardust_Core_V1_DiagnosticsService.Client(wrapping: client)
                .getDiagnosticsSnapshot(request: .init(message: .init()), options: options)
            return Self.mapServerStatus(snapshot.hasServerStatus ? snapshot.serverStatus : nil)
        }
    }

    // MARK: - Mapping (exposed to tests)

    static func mapMapEndpoint(_ dto: Stardust_Core_V1_MapEndpointResponse) -> MapEndpoint {
        MapEndpoint(
            enabled: dto.enabled,
            proxyURL: dto.proxyURL,
            unavailableReason: dto.unavailableReason)
    }

    /// Maps the optional server-status block; absent block → all-nil
    /// snapshot (no data), present block keeps per-field optionality.
    /// The proto carries no RSS/uptime fields, so those stay nil in live.
    static func mapServerStatus(_ dto: Stardust_Core_V1_ServerStatusInfo?) -> ServerStatusSnapshot {
        guard let dto else { return ServerStatusSnapshot() }
        return ServerStatusSnapshot(
            pingMs: dto.hasPingMs ? Int(dto.pingMs) : nil,
            online: dto.hasOnline ? dto.online : nil,
            playersOnline: dto.hasPlayersOnline ? Int(dto.playersOnline) : nil,
            playersMax: dto.hasPlayersMax ? Int(dto.playersMax) : nil,
            tps: dto.hasTps ? dto.tps : nil,
            mspt: dto.hasMspt ? dto.mspt : nil,
            rssMB: nil,
            uptime: nil,
            playerNames: dto.playerNames,
            unavailableReason: dto.unavailableReason)
    }
}
