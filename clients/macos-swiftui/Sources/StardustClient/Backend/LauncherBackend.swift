import Foundation

/// The operations the Stardust core exposes to a launcher client.
///
/// The protocol is the only seam between the interface and the core. Views
/// work with plain Swift models; ``GRPCLauncherBackend`` speaks gRPC to the
/// local daemon and ``MockLauncherBackend`` supplies deterministic demo data
/// in exactly the same shape.
public protocol LauncherBackend: Sendable {
    func serverRating() async throws -> ServerRating
    func playerAvatar(username: String) async throws -> Data

    func login(
        username: String, password: String,
        progress: @escaping @Sendable (OperationProgress) -> Void
    ) async throws
    func submitCode(_ code: String) async throws
    func startTelegramLink() async throws -> TelegramLink
    func accountProfile() async throws -> AccountProfile
    func setNameStyle(badgeID: Int?, gradientID: Int?) async throws
    func changeUsername(_ name: String) async throws
    func changePassword(current: String, new: String) async throws
    func unlinkTelegram(password: String) async throws
    func deleteAccount(password: String) async throws
    func uploadSkin(png: Data, slim: Bool) async throws
    func importSkin(source: String, keepSynced: Bool) async throws
    func renderText(_ runs: [GameTextRun], scale: Int) async throws -> Data
    func renderTurntable(
        _ request: PlayerRenderRequest, frames: Int,
        receive: @escaping @Sendable (TurntableFrame) async -> Void
    ) async throws
    func telegramLinked() async throws -> Bool

    func modChoices() async throws -> [ModChoice]

    /// Optional mods, shaders and resource packs of the build.
    func optionalContent() async throws -> [ModChoice]

    func news() async throws -> [NewsPost]
    func newsImage(url: String) async throws -> Data

    /// Waits until the running game exits; returns the crash summary,
    /// or `nil` after a normal exit.
    func awaitGameExit() async throws -> String?
    func setContentEnabled(modID: String, enabled: Bool) async throws

    /// Returns the core version and the protocol version it implements.
    ///
    /// - Throws: ``LauncherBackendError/unavailable`` when the core cannot be
    ///   reached, or a transport error reported by the core.
    func version() async throws -> CoreVersion

    /// Returns whether the core is serving requests.
    func health() async throws -> Bool

    /// Registers a new account through the core auth service and
    /// waits for the operation to finish (session established).
    func register(username: String, password: String) async throws

    /// Signs in through the core auth service (see ``register``).
    func login(username: String, password: String) async throws

    /// Ends the core session.
    func logout() async throws

    /// Passwordless sign-in via Telegram: asks the core to start the
    /// confirmation flow for a linked account and waits (reporting
    /// progress phases) until the user confirms in Telegram.
    func signInViaTelegram(
        username: String,
        progress: @escaping @Sendable (OperationProgress) -> Void
    ) async throws

    /// The current core session (anonymous when signed out).
    func session() async throws -> SessionInfo

    /// Flat item-texture PNG through the core's asset service.
    /// - Returns: PNG bytes, or nil when only a placeholder exists.
    func itemIcon(version: String, itemID: String) async throws -> Data?

    /// Player skin through the core (never fetched by the client).
    func playerSkin(username: String, headOnly: Bool) async throws -> PlayerSkin?

    /// Uploads recent GUI/protocol log entries to the core for
    /// backend telemetry. - Returns: accepted entry count.
    func ingestClientLogs(_ entries: [LauncherLogEntry]) async throws -> Int

    /// Whether the core reports it is safe to stop/restart right now
    /// (no active operations, game not running). The supervisor may
    /// restart a core automatically only when this is true (or the
    /// core is already dead); otherwise it must ask the user first.
    func safeToStop() async throws -> Bool

    /// The launcher variant the core currently tracks (design switch).
    func launcherState() async throws -> LauncherDesignState

    /// Asks the core to switch the launcher design: the core stops the
    /// tracked launcher (only when safe, or when `force` is set) and
    /// detached-launches `variant`. The core itself never dies.
    ///
    /// - Throws: ``LauncherBackendError/core`` with
    ///   `launcher.unsafe_to_stop` when stopping is currently unsafe
    ///   and `force` was not given.
    func switchLauncher(to variant: LauncherVariantKind, force: Bool) async throws -> LauncherSwitchOutcome

    /// Registers this already-running launcher with the core so a
    /// later design switch can stop exactly this process. The core
    /// verifies the pid against its configured variant binary.
    func registerLauncher(pid: Int32, variant: LauncherVariantKind) async throws

    /// Returns the launcher settings stored by the core.
    func settings() async throws -> LauncherSettings

    /// Applies `patch` and returns the resulting settings.
    ///
    /// - Parameter patch: The fields to change; omitted fields keep their value.
    func updateSettings(_ patch: LauncherSettingsPatch) async throws -> LauncherSettings

    /// Returns a snapshot of the core and game logs.
    func logs() async throws -> [LauncherLogEntry]

    /// Returns the build the launcher manages.
    func build() async throws -> LauncherBuild

    /// Installs the build files and returns the updated build.
    func install() async throws -> LauncherBuild

    /// Starts the game and returns the updated build.
    func launch() async throws -> LauncherBuild

    /// Stops the running game and returns the updated build.
    func stop() async throws -> LauncherBuild

    /// Whether this backend serves demo/fixture data (mock backend,
    /// or a core reporting demo mode in its version info). Drives the
    /// startup demo gate and demo-only surfaces such as Achievements.
    var isDemoMode: Bool { get }

    /// All achievements with their source (demo/server/unavailable).
    /// Backends without the service report `.unavailable`.
    func achievements() async throws -> AchievementsResult

    /// The map endpoint as served by the core (local proxy URL when
    /// enabled; the upstream address never reaches the client).
    func mapEndpoint() async throws -> MapEndpoint

    /// The game server's public status snapshot, measured by the core.
    /// Fields are individually optional — absence means "no data".
    func serverStatus() async throws -> ServerStatusSnapshot

    /// Installs the build, reporting operation progress as it streams.
    func install(progress: @escaping @Sendable (OperationProgress) -> Void) async throws -> LauncherBuild

    /// Starts the game, reporting operation progress as it streams.
    func launch(progress: @escaping @Sendable (OperationProgress) -> Void) async throws -> LauncherBuild
}

public extension LauncherBackend {
    /// The build's mods; empty when the backend has no mod list.
    func modChoices() async throws -> [ModChoice] { [] }

    func optionalContent() async throws -> [ModChoice] { try await modChoices() }

    func news() async throws -> [NewsPost] { throw LauncherBackendError.unsupported }
    func newsImage(url: String) async throws -> Data { throw LauncherBackendError.unsupported }

    func awaitGameExit() async throws -> String? { throw LauncherBackendError.unsupported }

    func setContentEnabled(modID: String, enabled: Bool) async throws {
        throw LauncherBackendError.unsupported
    }

    /// Returns the build the launcher manages.
    ///
    /// Backends that cannot describe a build report
    /// ``LauncherBackendError/unsupported``.
    func build() async throws -> LauncherBuild {
        throw LauncherBackendError.unsupported
    }

    /// Installs the build files.
    ///
    /// Backends without install support report
    /// ``LauncherBackendError/unsupported``.
    func install() async throws -> LauncherBuild {
        throw LauncherBackendError.unsupported
    }

    /// Starts the game.
    ///
    /// Backends without launch support report
    /// ``LauncherBackendError/unsupported``.
    func launch() async throws -> LauncherBuild {
        throw LauncherBackendError.unsupported
    }

    /// Stops the running game.
    ///
    /// Backends without stop support report
    /// ``LauncherBackendError/unsupported``.
    func stop() async throws -> LauncherBuild {
        throw LauncherBackendError.unsupported
    }

    /// The map endpoint. Backends without a map service report
    /// ``LauncherBackendError/unsupported``.
    func mapEndpoint() async throws -> MapEndpoint {
        throw LauncherBackendError.unsupported
    }

    /// The server status snapshot. Backends without one report
    /// ``LauncherBackendError/unsupported``.
    func serverStatus() async throws -> ServerStatusSnapshot {
        throw LauncherBackendError.unsupported
    }

    /// Demo data is off unless a backend overrides this.
    var isDemoMode: Bool { false }

    /// Safe-to-stop is unknown (unsafe) unless a backend overrides this.
    func safeToStop() async throws -> Bool { false }

    /// No launcher supervision unless a backend overrides this.
    func launcherState() async throws -> LauncherDesignState {
        throw LauncherBackendError.unsupported
    }

    /// Design switch is unavailable unless a backend overrides this.
    func switchLauncher(
        to variant: LauncherVariantKind, force: Bool
    ) async throws -> LauncherSwitchOutcome {
        throw LauncherBackendError.unsupported
    }

    /// Self-registration is a no-op unless a backend overrides this.
    func registerLauncher(pid: Int32, variant: LauncherVariantKind) async throws {}

    /// Auth is unavailable unless a backend overrides these.
    func register(username: String, password: String) async throws {
        throw LauncherBackendError.unsupported
    }

    func login(username: String, password: String) async throws {
        throw LauncherBackendError.unsupported
    }

    func logout() async throws {
        throw LauncherBackendError.unsupported
    }

    func signInViaTelegram(
        username: String,
        progress: @escaping @Sendable (OperationProgress) -> Void
    ) async throws {
        throw LauncherBackendError.unsupported
    }

    func session() async throws -> SessionInfo { .anonymous }

    /// No asset service: callers fall back to local symbols/drawing.
    func itemIcon(version: String, itemID: String) async throws -> Data? { nil }

    func playerSkin(username: String, headOnly: Bool) async throws -> PlayerSkin? { nil }

    /// Log ingest is a no-op without a core log service.
    func ingestClientLogs(_ entries: [LauncherLogEntry]) async throws -> Int { 0 }

    /// Achievements are unavailable unless a backend overrides this.
    func achievements() async throws -> AchievementsResult {
        throw LauncherBackendError.unsupported
    }

    /// Installs without progress reporting (the default).
    func install(progress: @escaping @Sendable (OperationProgress) -> Void) async throws -> LauncherBuild {
        try await install()
    }

    /// Launches without progress reporting (the default).
    func launch(progress: @escaping @Sendable (OperationProgress) -> Void) async throws -> LauncherBuild {
        try await launch()
    }
}
