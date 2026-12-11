import Foundation

/// Demo authentication mirroring the core demo AuthService: any
/// non-empty credentials succeed locally; the session username is
/// whatever the user typed. No password is ever stored or logged.
extension MockLauncherBackend {

    public func register(username: String, password: String) async throws {
        try await Task.sleep(for: operationDelay)
        sessionUsername = username
    }

    public func login(username: String, password: String) async throws {
        try await Task.sleep(for: operationDelay)
        sessionUsername = username
    }

    public func signInViaTelegram(
        username: String,
        progress: @escaping @Sendable (OperationProgress) -> Void
    ) async throws {
        progress(OperationProgress(fraction: 0.1, phase: "auth.starting"))
        try await Task.sleep(for: operationDelay)
        progress(OperationProgress(fraction: 0.2, phase: "auth.awaiting_telegram"))
        try await Task.sleep(for: operationDelay)
        sessionUsername = username
    }

    public func logout() async throws {
        sessionUsername = nil
    }

    public func session() -> SessionInfo {
        guard let sessionUsername else { return .anonymous }
        return SessionInfo(authenticated: true, username: sessionUsername)
    }
}
