import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// Authentication (`AuthService`): register/login run as core
/// operations; the session is established by the core and read back
/// via `GetSession`. Passwords go only to the local core over gRPC —
/// never logged (the protocol log records the RPC name, not payloads).
extension GRPCLauncherBackend {

    public func register(username: String, password: String) async throws {
        let started = try await withClient(rpc: "auth.register") { client, options in
            try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .register(request: .init(message: Self.credentials(username, password)), options: options)
        }
        resolvedKeyStore.authOperationID = started.operationID
        _ = try await awaitAuthOperation(started.operationID)
    }

    public func login(username: String, password: String) async throws {
        try await login(username: username, password: password, progress: { _ in })
    }

    public func login(
        username: String, password: String,
        progress: @escaping @Sendable (OperationProgress) -> Void
    ) async throws {
        let started = try await withClient(rpc: "auth.login") { client, options in
            try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .login(request: .init(message: Self.credentials(username, password)), options: options)
        }
        resolvedKeyStore.authOperationID = started.operationID
        _ = try await awaitAuthOperation(started.operationID, progress: progress)
    }

    public func signInViaTelegram(
        username: String,
        progress: @escaping @Sendable (OperationProgress) -> Void
    ) async throws {
        var request = Stardust_Core_V1_PasswordlessRequest()
        request.username = username
        let started = try await withClient(rpc: "auth.passwordless") { client, options in
            try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .startPasswordless(request: .init(message: request), options: options)
        }
        resolvedKeyStore.authOperationID = started.operationID
        _ = try await awaitAuthOperation(started.operationID, progress: progress)
    }

    public func logout() async throws {
        _ = try await withClient(rpc: "auth.logout") { client, options in
            try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .logout(request: .init(message: .init()), options: options)
        }
    }

    public func session() async throws -> SessionInfo {
        try await withClient(rpc: "auth.getSession") { client, options in
            let state = try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .getSession(request: .init(message: .init()), options: options)
            return Self.mapSession(state)
        }
    }

    // MARK: - Helpers (exposed to tests where noted)

    static func credentials(_ username: String, _ password: String) -> Stardust_Core_V1_CredentialsRequest {
        var request = Stardust_Core_V1_CredentialsRequest()
        request.username = username
        request.password = password
        return request
    }

    static func mapSession(_ dto: Stardust_Core_V1_SessionState) -> SessionInfo {
        SessionInfo(
            authenticated: dto.authenticated,
            username: dto.hasProfile ? dto.profile.username : nil,
            profileID: dto.hasProfile ? dto.profile.profileID : nil,
            banned: dto.hasProfile ? dto.profile.banned : false)
    }

    /// Consumes the auth operation stream until a terminal state.
    func awaitAuthOperation(
        _ operationID: String,
        progress: @escaping @Sendable (OperationProgress) -> Void = { _ in }
    ) async throws -> Stardust_Core_V1_OperationSnapshot {
        var request = Stardust_Core_V1_SubscribeOperationRequest()
        request.operationID = operationID
        let last: Stardust_Core_V1_OperationSnapshot? = try await withClient(
            rpc: "auth.subscribeOperation", logSuccess: false, deadline: .none
        ) { client, options in
            try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .subscribeOperation(request: .init(message: request), options: options) { response in
                    var latest: Stardust_Core_V1_OperationSnapshot?
                    for try await snapshot in response.messages {
                        latest = snapshot
                        progress(OperationProgress(
                            fraction: snapshot.progress, phase: snapshot.phase,
                            warnings: snapshot.warnings,
                            hint: snapshot.hasHint && !snapshot.hint.isEmpty ? snapshot.hint : nil))
                        if Self.isTerminal(snapshot.state) { break }
                    }
                    return latest
                }
        }
        return try Self.finishOperation(last)
    }
}
