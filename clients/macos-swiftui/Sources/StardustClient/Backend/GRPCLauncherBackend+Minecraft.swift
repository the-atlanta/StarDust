import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// Game-side operations against the core's `MinecraftService`: launch
/// (starting the operation and streaming it to a terminal state) and
/// stop (cancel the running launch operation, then confirm via the
/// game-state snapshot). Session handling lives entirely in the core —
/// tokens never cross this boundary (see proto).
extension GRPCLauncherBackend {

    /// Game-state values in which the game (or its launch) is active.
    static let activeGameStates: Set<String> = [
        "checking_env", "syncing", "preparing_runtime",
        "starting_process", "running", "stopping",
    ]

    static func isActiveGameState(_ state: String) -> Bool {
        activeGameStates.contains(state)
    }

    /// Starts the game without progress reporting (the plain path).
    public func launch() async throws -> LauncherBuild {
        try await launch(progress: { _ in })
    }

    /// Starts the game in the core and waits for the launch operation to
    /// finish (process spawned), reporting progress snapshots, then
    /// returns the refreshed build.
    public func launch(progress: @escaping @Sendable (OperationProgress) -> Void) async throws -> LauncherBuild {
        let operationID = try await startLaunch()
        do {
            _ = try await awaitMinecraftOperation(operationID, progress: progress)
        } catch {
            if Task.isCancelled { await cancelLaunch(operationID) }
            throw Task.isCancelled ? CancellationError() : error
        }
        return try await build()
    }

    /// Stops the running game: cancels the current launch operation (if
    /// the snapshot carries one) and polls the game state until it leaves
    /// the active states, then returns the refreshed build.
    public func stop() async throws -> LauncherBuild {
        let game = try await fetchGameState()
        if game.hasOperationID, !game.operationID.isEmpty {
            try await sendCancelLaunch(game.operationID)
        }
        for _ in 0..<30 {
            let current = try await fetchGameState()
            if !Self.isActiveGameState(current.state) { break }
            try await Task.sleep(for: .milliseconds(500))
        }
        return try await build()
    }

    // MARK: - MinecraftService calls

    func sendCancelLaunch(_ operationID: String) async throws {
        var request = Stardust_Core_V1_CancelLaunchRequest()
        request.operationID = operationID
        try await withClient(rpc: "minecraft.cancelLaunch") { client, options in
            _ = try await Stardust_Core_V1_MinecraftService.Client(wrapping: client)
                .cancelLaunch(request: .init(message: request), options: options)
        }
    }

    /// Cancels the core operation from an already cancelled task: runs
    /// detached so the RPC itself is not cancelled with it.
    private func cancelLaunch(_ operationID: String) async {
        await Task.detached { [self] in try? await sendCancelLaunch(operationID) }.value
    }

    func fetchGameState() async throws -> Stardust_Core_V1_GameState {
        try await withClient(rpc: "minecraft.getGameState", logSuccess: false) { client, options in
            try await Stardust_Core_V1_MinecraftService.Client(wrapping: client)
                .getGameState(request: .init(message: .init()), options: options)
        }
    }

    func startLaunch() async throws -> String {
        _ = try await resolvedInstanceRequest()
        let key = resolvedKeyStore.resolved ?? Self.provisionalKey
        return try await withClient(rpc: "minecraft.launch") { client, options in
            try await Stardust_Core_V1_MinecraftService.Client(wrapping: client)
                .launch(request: .init(message: Self.launchRequest(for: key)), options: options)
                .operationID
        }
    }

    /// Consumes the minecraft operation stream until a terminal state.
    func awaitMinecraftOperation(
        _ operationID: String,
        progress: @escaping @Sendable (OperationProgress) -> Void = { _ in }
    ) async throws -> Stardust_Core_V1_OperationSnapshot {
        var request = Stardust_Core_V1_SubscribeOperationRequest()
        request.operationID = operationID
        let last: Stardust_Core_V1_OperationSnapshot? = try await withClient(rpc: "minecraft.subscribeOperation", logSuccess: false, deadline: .none) { client, options in
            try await Stardust_Core_V1_MinecraftService.Client(wrapping: client)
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
}
