import Foundation
import GRPCCore

/// The player's choices over the build's optional files
/// (`ModpackService`): only what the manifest marks optional is offered.
extension GRPCLauncherBackend {

    public func modChoices() async throws -> [ModChoice] {
        try await optionalContent().filter { $0.folder == .mods }
    }

    public func optionalContent() async throws -> [ModChoice] {
        _ = try await resolvedInstanceRequest()
        return Self.mapContent(try await fetchModChoices())
    }

    public func setContentEnabled(modID: String, enabled: Bool) async throws {
        _ = try await resolvedInstanceRequest()
        let key = resolvedKeyStore.resolved ?? Self.provisionalKey
        var request = Stardust_Core_V1_SetModEnabledRequest()
        request.serverID = key.serverID
        request.buildKey = key.buildKey
        request.loader = key.loader
        request.modID = modID
        request.enabled = enabled
        _ = try await withClient(rpc: "modpack.setModEnabled") { client, options in
            try await Stardust_Core_V1_ModpackService.Client(wrapping: client)
                .setModEnabled(request: .init(message: request), options: options)
        }
    }

    /// Choices cover every managed file (configs included); only optional
    /// mods, shaders and resource packs are shown, by file name.
    static func mapContent(_ response: Stardust_Core_V1_ModChoicesResponse) -> [ModChoice] {
        response.choices.compactMap { choice -> ModChoice? in
            let path = choice.path.isEmpty ? choice.modID : choice.path
            let parts = path.split(separator: "/")
            guard choice.optional, parts.count == 2,
                let folder = ModChoice.Folder(rawValue: String(parts[0])),
                path.hasSuffix(".jar") || (folder != .mods && path.hasSuffix(".zip"))
            else { return nil }
            return ModChoice(
                id: String(parts[1].dropLast(4)), enabled: choice.enabled,
                folder: folder, modID: choice.modID,
                name: choice.displayName, version: choice.version)
        }
    }
}
