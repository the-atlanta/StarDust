import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// Build-side operations against the core's `ModpackService`: manifest
/// state, mod choices (installed detection) and the sync operation that
/// installs/updates the build, with progress streamed back.
extension GRPCLauncherBackend {

    // MARK: - Instance identity

    /// A resolved instance key: the build identity reported by the core.
    typealias ResolvedKey = (serverID: String, buildKey: String, loader: String, channel: String)

    /// The provisional key used before the manifest has been fetched.
    /// Its build_key/loader segments are placeholders — the manifest
    /// response replaces them (see `resolvedKey(manifest:)`).
    static var provisionalKey: ResolvedKey {
        (instanceServerID, instanceBuildKey, instanceLoader, instanceChannel)
    }

    /// Derives the real instance key from a manifest state: the core's
    /// server/build/loader/channel win, provisional values fill gaps.
    /// The loader in particular must come from the manifest (the real
    /// Stardust build is Fabric, not the provisional NeoForge guess),
    /// or launch-time loader installation looks up the wrong artifacts.
    static func resolvedKey(manifest: Stardust_Core_V1_ManifestState) -> ResolvedKey {
        (
            manifest.serverID.isEmpty ? instanceServerID : manifest.serverID,
            manifest.buildKey.isEmpty ? instanceBuildKey : manifest.buildKey,
            manifest.loader.isEmpty ? instanceLoader : manifest.loader,
            manifest.channel.isEmpty ? instanceChannel : manifest.channel
        )
    }

    private static func instanceRequest(for key: ResolvedKey) -> Stardust_Core_V1_GetInstanceRequest {
        var request = Stardust_Core_V1_GetInstanceRequest()
        request.serverID = key.serverID
        request.buildKey = key.buildKey
        request.loader = key.loader
        request.channel = key.channel
        return request
    }

    /// The instance request for the resolved key (provisional until the
    /// first manifest fetch resolves it).
    func instanceRequest() -> Stardust_Core_V1_GetInstanceRequest {
        Self.instanceRequest(for: resolvedKeyStore.resolved ?? Self.provisionalKey)
    }

    /// The resolved instance request, fetching the manifest first when
    /// the key has not been resolved yet in this process.
    func resolvedInstanceRequest() async throws -> Stardust_Core_V1_GetInstanceRequest {
        if resolvedKeyStore.resolved == nil {
            _ = try await fetchManifestState()
        }
        return instanceRequest()
    }

    static func syncRequest(for key: ResolvedKey) -> Stardust_Core_V1_SyncNowRequest {
        var request = Stardust_Core_V1_SyncNowRequest()
        request.serverID = key.serverID
        request.buildKey = key.buildKey
        request.loader = key.loader
        request.channel = key.channel
        return request
    }

    static func launchRequest(for key: ResolvedKey) -> Stardust_Core_V1_LaunchRequest {
        var request = Stardust_Core_V1_LaunchRequest()
        request.serverID = key.serverID
        request.buildKey = key.buildKey
        request.loader = key.loader
        request.channel = key.channel
        return request
    }

    // MARK: - LauncherBackend

    /// The managed build, mapped from the core's manifest state, the
    /// mod-choice presence and the live game state.
    ///
    /// When the core answers but the manifest fetch fails (admin server
    /// unreachable, unauthorized, …), a placeholder build is returned
    /// instead of throwing: Install stays present and the failure text
    /// rides along as a warning for the banner to show verbatim.
    /// Transport failures (`unavailable`) still throw.
    public func build() async throws -> LauncherBuild {
        do {
            let manifest = try await fetchManifestState()
            let choices = try? await fetchModChoices()
            let game = try? await fetchGameState()
            return Self.mapBuild(
                manifest: manifest,
                choicesPresent: choices.map(Self.choicesInstalled),
                game: game)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            // The core maps manifest-fetch network failures to UNAVAILABLE,
            // indistinguishable from a dead core at this layer. If the core
            // still answers a cheap unary call, it is alive and the failure
            // is the manifest fetch — surface a placeholder build (Install
            // stays present, error rides as a warning). Only when the core
            // does not answer at all does the error propagate.
            guard let game = try? await fetchGameState() else { throw error }
            return Self.placeholderBuild(
                errorText: Self.errorText(error),
                running: game.state == "running",
                warnings: game.warnings)
        }
    }

    /// Installs without progress reporting (the plain protocol path).
    public func install() async throws -> LauncherBuild {
        try await install(progress: { _ in })
    }

    /// Starts a sync in the core and waits for it to finish, streaming
    /// operation snapshots (no deadline: downloads take minutes) and
    /// reporting each snapshot as progress.
    public func install(progress: @escaping @Sendable (OperationProgress) -> Void) async throws -> LauncherBuild {
        let operationID = try await startSync()
        let finished = try await awaitModpackOperation(operationID, progress: progress)
        var result = try await build()
        if !finished.warnings.isEmpty {
            result.warnings = finished.warnings
                + result.warnings.filter { !finished.warnings.contains($0) }
        }
        return result
    }

    // MARK: - ModpackService calls

    func fetchManifestState() async throws -> Stardust_Core_V1_ManifestState {
        let manifest = try await withClient(rpc: "modpack.getManifestState", deadline: .seconds(.seconds(30))) { client, options in
            try await Stardust_Core_V1_ModpackService.Client(wrapping: client)
                .getManifestState(request: .init(message: instanceRequest()), options: options)
        }
        let resolved = Self.resolvedKey(manifest: manifest)
        resolvedKeyStore.setResolved(
            serverID: resolved.serverID, buildKey: resolved.buildKey,
            loader: resolved.loader, channel: resolved.channel)
        return manifest
    }

    func fetchModChoices() async throws -> Stardust_Core_V1_ModChoicesResponse {
        try await withClient(rpc: "modpack.getModChoices", deadline: .seconds(.seconds(30))) { client, options in
            try await Stardust_Core_V1_ModpackService.Client(wrapping: client)
                .getModChoices(request: .init(message: instanceRequest()), options: options)
        }
    }

    func startSync() async throws -> String {
        _ = try await resolvedInstanceRequest()
        let key = resolvedKeyStore.resolved ?? Self.provisionalKey
        return try await withClient(rpc: "modpack.syncNow") { client, options in
            try await Stardust_Core_V1_ModpackService.Client(wrapping: client)
                .syncNow(request: .init(message: Self.syncRequest(for: key)), options: options)
                .operationID
        }
    }

    /// Consumes the modpack operation stream until a terminal state.
    func awaitModpackOperation(
        _ operationID: String,
        progress: @escaping @Sendable (OperationProgress) -> Void = { _ in }
    ) async throws -> Stardust_Core_V1_OperationSnapshot {
        var request = Stardust_Core_V1_SubscribeOperationRequest()
        request.operationID = operationID
        let last: Stardust_Core_V1_OperationSnapshot? = try await withClient(rpc: "modpack.subscribeOperation", logSuccess: false, deadline: .none) { client, options in
            try await Stardust_Core_V1_ModpackService.Client(wrapping: client)
                .subscribeOperation(request: .init(message: request), options: options) { response in
                    var latest: Stardust_Core_V1_OperationSnapshot?
                    for try await snapshot in response.messages {
                        latest = snapshot
                        progress(OperationProgress(
                            fraction: snapshot.progress, phase: snapshot.phase,
                            warnings: snapshot.warnings,
                            downloadedBytes: snapshot.hasDownloadedBytes ? Int64(clamping: snapshot.downloadedBytes) : nil,
                            totalBytes: snapshot.hasTotalBytes ? Int64(clamping: snapshot.totalBytes) : nil,
                            etaSecs: snapshot.hasEtaSecs ? snapshot.etaSecs : nil))
                        if Self.isTerminal(snapshot.state) { break }
                    }
                    return latest
                }
        }
        return try Self.finishOperation(last)
    }

    // MARK: - Mapping (exposed to tests)

    /// Whether the build is installed: every *enabled* choice is present
    /// on disk. Disabled choices may legitimately be absent (not
    /// downloaded, or stored only as `.dis`), so they don't count.
    static func choicesInstalled(_ response: Stardust_Core_V1_ModChoicesResponse) -> Bool {
        !response.choices.isEmpty && response.choices.allSatisfy { !$0.enabled || $0.present }
    }

    /// Maps manifest + choices + game state to the client build model.
    static func mapBuild(
        manifest: Stardust_Core_V1_ManifestState,
        choicesPresent: Bool?,
        game: Stardust_Core_V1_GameState?
    ) -> LauncherBuild {
        LauncherBuild(
            name: manifest.serverID.isEmpty ? "Stardust" : manifest.serverID,
            version: manifest.buildKey,
            minecraft: manifest.mcVersion,
            loader: manifest.loader,
            installed: choicesPresent ?? false,
            running: game?.state == "running",
            folder: nil,
            warnings: game?.warnings ?? [])
    }

    /// The build shown when the core is reachable but the manifest fetch
    /// failed: not installed, with the core's error text as a warning.
    static func placeholderBuild(errorText: String, running: Bool, warnings: [String]) -> LauncherBuild {
        LauncherBuild(
            name: "Stardust",
            version: "",
            minecraft: "",
            loader: "",
            installed: false,
            running: running,
            folder: nil,
            warnings: [errorText] + warnings.filter { $0 != errorText })
    }

    // MARK: - Operation helpers (shared with the Minecraft extension)

    /// Terminal operation states in the core registry.
    static let terminalStates: Set<String> = ["succeeded", "failed", "cancelled"]

    static func isTerminal(_ state: String) -> Bool {
        terminalStates.contains(state)
    }

    /// Interprets a finished operation stream: succeeded returns the last
    /// snapshot, failed throws the core's error text, cancelled throws
    /// `CancellationError` (the UI maps it back to idle).
    static func finishOperation(
        _ last: Stardust_Core_V1_OperationSnapshot?
    ) throws -> Stardust_Core_V1_OperationSnapshot {
        guard let last else {
            throw LauncherBackendError.core("operation stream ended without a snapshot")
        }
        if last.state == "cancelled" { throw CancellationError() }
        if last.state == "failed" {
            var text = errorInfoText(last.hasError ? last.error : nil)
                ?? "operation failed (\(last.phase))"
            if last.hasError, last.error.phase.isEmpty, !last.phase.isEmpty {
                text += " [\(last.phase)]"
            }
            throw LauncherBackendError.core(text)
        }
        guard last.state == "succeeded" else {
            throw LauncherBackendError.core(
                "operation stream ended in state \(last.state) (\(last.phase))")
        }
        return last
    }

    /// Formats an `ErrorInfo` verbatim: its stable `code`, plus kind and
    /// phase when present. The core sends no human message by design.
    static func errorInfoText(_ info: Stardust_Core_V1_ErrorInfo?) -> String? {
        guard let info else { return nil }
        let kind = kindText(info.kind)
        let code = info.code.isEmpty ? kind : info.code
        if info.phase.isEmpty { return code }
        return "\(code) [\(info.phase)]"
    }

    static func kindText(_ kind: Stardust_Core_V1_ErrorKind) -> String {
        switch kind {
        case .unspecified: "unspecified"
        case .invalidInput: "invalid_input"
        case .unauthorized: "unauthorized"
        case .banned: "banned"
        case .notFound: "not_found"
        case .conflict: "conflict"
        case .integrityMismatch: "integrity_mismatch"
        case .diskFull: "disk_full"
        case .permissionDenied: "permission_denied"
        case .networkTransient: "network_transient"
        case .networkPermanent: "network_permanent"
        case .rateLimited: "rate_limited"
        case .unsupportedLoader: "unsupported_loader"
        case .corruptState: "corrupt_state"
        case .cancelled: "cancelled"
        case .busy: "busy"
        case .coreDegradedSecretStore: "core_degraded_secret_store"
        case .offlineStaleCache: "offline_stale_cache"
        case .UNRECOGNIZED(let value): "unknown(\(value))"
        }
    }

    /// Human-readable text for any thrown error, preserving the core's
    /// own RPC status (code + message) verbatim where available.
    static func errorText(_ error: Error) -> String {
        if let rpcError = error as? RPCError {
            return rpcError.message.isEmpty
                ? "\(rpcError.code)"
                : "\(rpcError.code): \(rpcError.message)"
        }
        return error.localizedDescription
    }
}
