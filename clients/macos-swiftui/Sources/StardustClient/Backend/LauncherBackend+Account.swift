import Foundation

/// The account tab. Backends without it refuse.
public extension LauncherBackend {
    func accountProfile() async throws -> AccountProfile { throw LauncherBackendError.unsupported }
    func setNameStyle(badgeID: Int?, gradientID: Int?) async throws { throw LauncherBackendError.unsupported }
    func changeUsername(_ name: String) async throws { throw LauncherBackendError.unsupported }
    func changePassword(current: String, new: String) async throws { throw LauncherBackendError.unsupported }
    func unlinkTelegram(password: String) async throws { throw LauncherBackendError.unsupported }
    func deleteAccount(password: String) async throws { throw LauncherBackendError.unsupported }
    func uploadSkin(png: Data, slim: Bool) async throws { throw LauncherBackendError.unsupported }
    func importSkin(source: String, keepSynced: Bool) async throws { throw LauncherBackendError.unsupported }
    func renderText(_ runs: [GameTextRun], scale: Int) async throws -> Data {
        throw LauncherBackendError.unsupported
    }
    func renderTurntable(
        _ request: PlayerRenderRequest, frames: Int,
        receive: @escaping @Sendable (TurntableFrame) async -> Void
    ) async throws {
        throw LauncherBackendError.unsupported
    }
}
