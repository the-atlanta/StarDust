import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// A launcher backend that speaks gRPC to the local Stardust core.
///
/// The transport is plaintext HTTP/2 over loopback, matching the daemon's
/// local-only listener. The deployment target is macOS 26 (the gRPC Swift 2
/// transport requires macOS 15 or later), so no availability checks remain.
public struct GRPCLauncherBackend: LauncherBackend {
    /// The loopback port of the core.
    public let port: UInt16
    /// The per-call deadline for unary RPCs.
    let timeout: Duration
    /// Cache of the instance key resolved from the core's manifest
    /// state (see `GRPCLauncherBackend+Build.swift`). Shared by copies.
    let resolvedKeyStore = ResolvedKeyStore()

    /// Provisional instance identity used for the first manifest fetch.
    /// The core requires non-empty key segments (empty is invalid); the
    /// real build_key/loader come back in `ManifestState` and replace
    /// these for every subsequent call (see `resolvedInstanceKey`).
    static let instanceServerID = "stardust"
    static let instanceBuildKey = "main"
    static let instanceLoader = "neoforge"
    static let instanceChannel = "stable"

    /// Per-call deadline policy: backend default, none (long-running
    /// operation streams), or an explicit duration (manifest fetches can
    /// legitimately take longer than a version ping).
    enum CallDeadline {
        case backend
        case none
        case seconds(Duration)
    }

    /// Creates a backend.
    ///
    /// - Parameters:
    ///   - port: The loopback port of the core; `0` simulates an unreachable
    ///     daemon and is useful in tests.
    ///   - timeout: The deadline applied to each RPC.
    public init(port: UInt16 = 47627, timeout: Duration = .seconds(3)) {
        self.port = port
        self.timeout = timeout
    }

    public func version() async throws -> CoreVersion {
        return try await withClient(rpc: "core.getVersion") { client, options in
            let result = try await Stardust_Core_V1_CoreService.Client(wrapping: client)
                .getVersion(request: .init(message: .init()), options: options)
            return CoreVersion(
                core: result.core, protocolVersion: result.`protocol`,
                demoMode: result.hasDemoMode ? result.demoMode : false)
        }
    }

    public func health() async throws -> Bool {
        return try await withClient(rpc: "core.health") { client, options in
            try await Stardust_Core_V1_CoreService.Client(wrapping: client)
                .health(request: .init(message: .init()), options: options).serving
        }
    }

    /// The core's own safe-to-stop verdict (HealthStatus.safe_to_stop).
    public func safeToStop() async throws -> Bool {
        try await withClient(rpc: "core.health") { client, options in
            try await Stardust_Core_V1_CoreService.Client(wrapping: client)
                .health(request: .init(message: .init()), options: options).safeToStop
        }
    }

    public func settings() async throws -> LauncherSettings {
        return try await withClient(rpc: "settings.get") { client, options in
            let result = try await Stardust_Core_V1_SettingsService.Client(wrapping: client)
                .getSettings(request: .init(message: .init()), options: options)
            return Self.mapSettings(result)
        }
    }

    public func updateSettings(_ patch: LauncherSettingsPatch) async throws -> LauncherSettings {
        return try await withClient(rpc: "settings.update") { client, options in
            var message = Stardust_Core_V1_SettingsPatch()
            if let value = patch.dynamicColor { message.dynamicColor = value }
            if let value = patch.legacyDesign { message.legacyDesign = value }
            if let value = patch.animations { message.animations = value }
            if let value = patch.downloadConcurrency { message.downloadConcurrency = value }
            if let value = patch.preloadDisabledMods { message.preloadDisabledMods = value }
            if let value = patch.jvmCollector { message.jvmCollector = value }
            if let value = patch.jvmPreset { message.jvmPreset = value }
            if !patch.jvmCustomArgs.isEmpty { message.jvmCustomArgs = patch.jvmCustomArgs }
            if let value = patch.updateChannel { message.updateChannel = value }
            let result = try await Stardust_Core_V1_SettingsService.Client(wrapping: client)
                .updateSettings(request: .init(message: message), options: options)
            return Self.mapSettings(result)
        }
    }

    /// Runs `operation` on a fresh client and maps transport failures.
    ///
    /// Connection failures and deadlines become
    /// ``LauncherBackendError/unavailable``; RPC status errors from the core
    /// are rethrown unchanged so callers can show the core's own message.
    func withClient<T: Sendable>(
        rpc: String = "rpc",
        logSuccess: Bool = true,
        deadline: CallDeadline = .backend,
        _ operation: (GRPCClient<HTTP2ClientTransport.Posix>, CallOptions) async throws -> T
    ) async throws -> T {
        guard port != 0 else { throw LauncherBackendError.unavailable }
        let started = Date()
        do {
            let transport = try HTTP2ClientTransport.Posix(
                target: .ipv4(address: "127.0.0.1", port: Int(port)), transportSecurity: .plaintext
            )
            var options = CallOptions.defaults
            switch deadline {
            case .backend: options.timeout = timeout
            case .none: options.timeout = nil
            case .seconds(let value): options.timeout = value
            }
            let result = try await withGRPCClient(transport: transport) { client in
                try await operation(client, options)
            }
            if logSuccess {
                ClientLogStore.shared.append(
                    source: .protocol, level: .debug, target: "grpc",
                    message: "\(rpc) finished in \( Self.milliseconds(since: started))ms")
            }
            return result
        } catch {
            try Task.checkCancellation()
            if let error = error as? RPCError, error.code != .unavailable && error.code != .deadlineExceeded {
                // Core RPC failures become typed core errors; the raw
                // GRPCCore.RPCError text must never reach the UI.
                let text = Self.errorText(error)
                ClientLogStore.shared.append(
                    source: .protocol, level: .warn, target: "grpc",
                    message: "\(rpc) failed after \(Self.milliseconds(since: started))ms: \(text)")
                throw LauncherBackendError.core(text)
            }
            ClientLogStore.shared.append(
                source: .protocol, level: .warn, target: "grpc",
                message: "\(rpc) transport failure after \(Self.milliseconds(since: started))ms")
            throw LauncherBackendError.unavailable
        }
    }

    /// Whole milliseconds elapsed since `started` (for protocol logs).
    static func milliseconds(since started: Date) -> Int {
        Int(Date().timeIntervalSince(started) * 1000)
    }

    /// Converts a protobuf settings message into the client model.
    ///
    /// Exposed to tests so the wire-to-model mapping is verified without a
    /// running core.
    static func mapSettings(_ dto: Stardust_Core_V1_Settings) -> LauncherSettings {
        .init(
            dynamicColor: dto.dynamicColor,
            legacyDesign: dto.legacyDesign,
            animations: dto.animations,
            downloadConcurrency: dto.downloadConcurrency,
            preloadDisabledMods: dto.preloadDisabledMods,
            jvmCollector: dto.jvmCollector,
            jvmPreset: dto.jvmPreset,
            jvmCustomArgs: dto.jvmCustomArgs,
            updateChannel: dto.updateChannel
        )
    }

    /// Converts a protobuf log entry into the client model.
    ///
    /// Exposed to tests so the wire-to-model mapping is verified without a
    /// running core.
    static func mapLogEntry(_ dto: Stardust_Core_V1_LogEntry) -> LauncherLogEntry {
        let source: LauncherLogSource
        switch dto.source {
        case .game: source = .game
        case .core, .installer: source = .core
        case .launcher: source = .launcher
        case .protocol: source = .protocol
        case .unspecified: source = .core
        case .UNRECOGNIZED: source = .launcher
        }
        let level: LauncherLogLevel
        switch dto.level {
        case .debug: level = .debug
        case .trace: level = .trace
        case .info: level = .info
        case .warn: level = .warn
        case .error: level = .error
        case .unspecified: level = .unknown
        case .UNRECOGNIZED: level = .unknown
        }
        return .init(
            timestamp: Date(timeIntervalSince1970: Double(dto.timestampMs) / 1000),
            source: source,
            level: level,
            target: dto.target,
            message: dto.message
        )
    }
}


/// Thread-safe cache for the instance key resolved from the core.
/// The backend is a value type copied into the protocol existential;
/// the store is a reference so copies share the resolved key.
final class ResolvedKeyStore: @unchecked Sendable {
    private let lock = NSLock()
    private var authOperation = ""

    /// The sign-in operation currently waiting, for code submission.
    var authOperationID: String {
        get { lock.withLock { authOperation } }
        set { lock.withLock { authOperation = newValue } }
    }
    private var key: (serverID: String, buildKey: String, loader: String, channel: String)?

    var resolved: (serverID: String, buildKey: String, loader: String, channel: String)? {
        lock.lock()
        defer { lock.unlock() }
        return key
    }

    func setResolved(serverID: String, buildKey: String, loader: String, channel: String) {
        lock.lock()
        defer { lock.unlock() }
        key = (serverID, buildKey, loader, channel)
    }
}
