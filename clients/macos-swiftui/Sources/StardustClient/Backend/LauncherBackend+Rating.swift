import Foundation

/// Server rating. Backends without it refuse.
public extension LauncherBackend {
    func serverRating() async throws -> ServerRating { throw LauncherBackendError.unsupported }
    func playerAvatar(username: String) async throws -> Data { throw LauncherBackendError.unsupported }
}
