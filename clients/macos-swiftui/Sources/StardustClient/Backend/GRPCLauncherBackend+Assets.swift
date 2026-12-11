import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// Assets through the core (`AssetsService`) and client-log ingest
/// (`LogService`): the launcher never fetches skins/item textures or
/// uploads logs anywhere but the local core.
extension GRPCLauncherBackend {

    /// Flat item texture PNG from the downloaded game assets.
    /// - Returns: PNG bytes, or nil when the core has only a placeholder.
    public func itemIcon(version: String, itemID: String) async throws -> Data? {
        var request = Stardust_Core_V1_GetItemIconRequest()
        request.version = version
        request.itemID = itemID
        let response = try await withClient(rpc: "assets.getItemIcon") { client, options in
            try await Stardust_Core_V1_AssetsService.Client(wrapping: client)
                .getItemIcon(request: .init(message: request), options: options)
        }
        return Self.mapItemIcon(response)
    }

    /// Player skin texture through the core (Mojang profile, core-cached).
    public func playerSkin(username: String, headOnly: Bool = false) async throws -> PlayerSkin? {
        var request = Stardust_Core_V1_GetPlayerSkinRequest()
        request.username = username
        request.headOnly = headOnly
        let response = try await withClient(rpc: "assets.getPlayerSkin") { client, options in
            try await Stardust_Core_V1_AssetsService.Client(wrapping: client)
                .getPlayerSkin(request: .init(message: request), options: options)
        }
        return Self.mapPlayerSkin(response)
    }

    /// Uploads local launcher/protocol log entries to the core for
    /// backend telemetry (the core redacts secrets before forwarding).
    /// - Returns: number of accepted entries.
    public func ingestClientLogs(_ entries: [LauncherLogEntry]) async throws -> Int {
        var request = Stardust_Core_V1_IngestClientLogsRequest()
        request.launcher = "macos"
        request.entries = entries.map(Self.mapClientLogEntry)
        let response = try await withClient(rpc: "logs.ingest") { client, options in
            try await Stardust_Core_V1_LogService.Client(wrapping: client)
                .ingestClientLogs(request: .init(message: request), options: options)
        }
        return Int(clamping: response.accepted)
    }

    // MARK: - Mapping (exposed to tests)

    static func mapItemIcon(_ dto: Stardust_Core_V1_GetItemIconResponse) -> Data? {
        dto.png.isEmpty ? nil : dto.png
    }

    static func mapPlayerSkin(_ dto: Stardust_Core_V1_GetPlayerSkinResponse) -> PlayerSkin? {
        guard !dto.skinPng.isEmpty else { return nil }
        let model: SkinModel
        switch dto.model {
        case .classic: model = .classic
        case .slim: model = .slim
        default: model = .unspecified
        }
        return PlayerSkin(
            png: dto.skinPng, model: model,
            capePNG: dto.hasCapePng && !dto.capePng.isEmpty ? dto.capePng : nil)
    }

    static func mapClientLogEntry(_ entry: LauncherLogEntry) -> Stardust_Core_V1_ClientLogEntry {
        var dto = Stardust_Core_V1_ClientLogEntry()
        dto.timestampMs = Int64(entry.timestamp.timeIntervalSince1970 * 1000)
        dto.level = entry.level.rawValue
        dto.source = entry.source.rawValue
        dto.target = entry.target
        // Core enforces ≤8KiB per message; pre-truncate defensively.
        dto.message = String(entry.message.prefix(8000))
        return dto
    }
}
