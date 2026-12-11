/// Telegram linking and code confirmation. Backends without them refuse.
public extension LauncherBackend {
    func login(
        username: String, password: String,
        progress: @escaping @Sendable (OperationProgress) -> Void
    ) async throws {
        try await login(username: username, password: password)
    }

    func submitCode(_ code: String) async throws { throw LauncherBackendError.unsupported }

    func startTelegramLink() async throws -> TelegramLink { throw LauncherBackendError.unsupported }

    func telegramLinked() async throws -> Bool { throw LauncherBackendError.unsupported }
}
