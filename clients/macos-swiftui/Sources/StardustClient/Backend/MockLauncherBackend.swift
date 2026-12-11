import Foundation

/// An in-memory ``LauncherBackend`` for demos, previews and tests.
///
/// The mock behaves like a tiny core: it remembers settings patches, tracks
/// the install/launch/stop lifecycle and serves either short sample logs or a
/// fixture file. Every operation can be delayed to make progress states
/// visible in the interface.
public actor MockLauncherBackend: LauncherBackend {
    private var preferences: LauncherSettings
    private let fixtureURL: URL?
    let operationDelay: Duration
    private var cachedLogs: [LauncherLogEntry]?
    /// Current demo session username (nil = signed out).
    var sessionUsername: String?
    /// Parsed achievements dataset, loaded on first request.
    var cached: [Achievement]?
    /// Core-tracked launcher design for the mock supervisor (demo only).
    var trackedDesign = LauncherDesignState.none
    /// Next fake pid handed out by the mock launcher supervisor.
    var nextDesignPid: Int64 = 900_000
    private var currentBuild = LauncherBuild(
        name: "Stardust", version: "0.4.9", minecraft: "1.21.1", loader: "NeoForge 21.1.234",
        folder: URL(filePath: NSHomeDirectory()).appending(path: ".stardust")
    )

    /// Creates a mock backend.
    ///
    /// - Parameters:
    ///   - settings: The initial settings snapshot.
    ///   - logFixture: An NDJSON file to serve from ``logs()``; sample rows are
    ///     used when `nil`.
    ///   - operationDelay: How long install and launch pretend to work.
    public init(
        settings: LauncherSettings = .init(),
        logFixture: URL? = nil,
        operationDelay: Duration = .milliseconds(400)
    ) {
        self.preferences = settings
        self.fixtureURL = logFixture
        self.operationDelay = operationDelay
    }

    public func version() -> CoreVersion { .init(core: "mock", protocolVersion: "1", demoMode: true) }

    /// Demo data is active.
    public nonisolated var isDemoMode: Bool { true }

    public func health() -> Bool { true }

    /// The demo core is always safe to restart.
    public func safeToStop() -> Bool { true }

    public func settings() -> LauncherSettings { preferences }

    public func build() async throws -> LauncherBuild { currentBuild }

    public func install() async throws -> LauncherBuild {
        try await Task.sleep(for: operationDelay)
        currentBuild.installed = true
        return currentBuild
    }

    /// Simulated install progress (demo only; plain `install()` above
    /// remains the instant path used by tests).
    public func install(progress: @escaping @Sendable (OperationProgress) -> Void) async throws -> LauncherBuild {
        for (fraction, phase) in [
            (0.1, "sync.fetching_manifest"), (0.2, "sync.planning"),
            (0.55, "sync.downloading"), (0.9, "sync.downloading"),
        ] {
            progress(OperationProgress(fraction: fraction, phase: phase))
            try await Task.sleep(for: operationDelay * 6)
        }
        return try await install()
    }

    public func launch() async throws -> LauncherBuild {
        guard currentBuild.installed else { throw LauncherBackendError.unsupported }
        try await Task.sleep(for: operationDelay)
        currentBuild.running = true
        return currentBuild
    }

    /// Simulated launch progress (demo only).
    public func launch(progress: @escaping @Sendable (OperationProgress) -> Void) async throws -> LauncherBuild {
        progress(OperationProgress(fraction: 0.2, phase: "launch.checking_env"))
        try await Task.sleep(for: operationDelay * 6)
        progress(OperationProgress(fraction: 0.6, phase: "launch.starting_process"))
        try await Task.sleep(for: operationDelay * 6)
        return try await launch()
    }

    public func stop() async throws -> LauncherBuild {
        currentBuild.running = false
        return currentBuild
    }

    /// Demo map endpoint: the mock may name the direct upstream URL —
    /// the live app only ever loads the core proxy URL.
    public func mapEndpoint() -> MapEndpoint {
        MapEndpoint(enabled: true, proxyURL: "https://map.stardust-mc.xyz", unavailableReason: "")
    }

    /// Demo server status fixture (mirrors the app's sample server).
    public func serverStatus() -> ServerStatusSnapshot {
        ServerStatusSnapshot(
            pingMs: 42,
            online: true,
            playersOnline: 8,
            playersMax: 20,
            tps: 19.8,
            mspt: 24.3,
            rssMB: 486,
            uptime: "6 d 4 h",
            playerNames: ["Nikki", "Steve", "Alex", "Kai", "Mira", "Dima", "Lera", "Sasha"],
            unavailableReason: "")
    }

    public func updateSettings(_ patch: LauncherSettingsPatch) -> LauncherSettings {
        if let value = patch.dynamicColor { preferences.dynamicColor = value }
        if let value = patch.legacyDesign { preferences.legacyDesign = value }
        if let value = patch.animations { preferences.animations = value }
        return preferences
    }

    public func logs() throws -> [LauncherLogEntry] {
        if let cachedLogs { return cachedLogs }
        let entries = if let fixtureURL {
            try Self.readFixture(fixtureURL)
        } else {
            Self.sampleLogs
        }
        cachedLogs = entries
        return entries
    }

    /// Decodes an NDJSON fixture with millisecond timestamps.
    private static func readFixture(_ url: URL) throws -> [LauncherLogEntry] {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .millisecondsSince1970
        return try Data(contentsOf: url).split(separator: 0x0A).map { line in
            try decoder.decode(LauncherLogEntry.self, from: Data(line))
        }
    }

    private static let sampleRows: [(LauncherLogSource, LauncherLogLevel, String, String)] = [
        (.launcher, .info, "core::launch", "Validating build manifest"),
        (.launcher, .debug, "core::modpack", "Manifest loaded from cache"),
        (.game, .info, "Render thread", "Loading Minecraft resources"),
        (.game, .trace, "Worker", "Preparing textures"),
        (.game, .warn, "Render thread", "Preferred shader is unavailable"),
        (.game, .error, "Render thread", "Failed to load test pack"),
        (.launcher, .unknown, "stderr", "Process finished the test session"),
    ]

    private static let sampleLogs = sampleRows.enumerated().map { index, row in
        LauncherLogEntry(
            timestamp: Date(timeIntervalSince1970: 1_800_000_000 + Double(index)),
            source: row.0,
            level: row.1,
            target: row.2,
            message: row.3
        )
    }
}
