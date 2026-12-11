import StardustClient
import Foundation

// MARK: - Demo actions

extension AppState {
    /// Enables or disables a mod.
    ///
    /// Locked mods belong to another profile and only produce an explanation.
    ///
    /// - Parameter modID: The identifier of the mod.
    func toggle(modID: UUID) {
        guard let index = mods.firstIndex(where: { $0.id == modID }) else { return }
        guard !mods[index].isLocked else {
            toast(String(localized: "The mod is unavailable in this profile"), icon: "lock.fill")
            return
        }
        mods[index].isEnabled.toggle()
        let mod = mods[index]
        toast(
            mod.isEnabled
                ? String(localized: "\(mod.name) enabled")
                : String(localized: "\(mod.name) disabled"),
            icon: mod.isEnabled ? "checkmark.circle.fill" : "minus.circle.fill"
        )
    }

    /// Switches the mod profile and locks mods that belong to the other one.
    ///
    /// The Custom profile unlocks every mod and leaves the enabled state
    /// untouched: the user curates the set themselves.
    ///
    /// - Parameter profile: The profile to select.
    func select(profile: ModProfile) {
        selectedProfile = profile
        for index in mods.indices {
            guard let modProfile = mods[index].profile else { continue }
            mods[index].isLocked = profile != .custom && modProfile != profile
            if mods[index].isLocked { mods[index].isEnabled = false }
        }
        toast(String(localized: "Profile: \(profile.title)"), icon: "slider.horizontal.3")
    }

    /// Switches between the public and the test (admin) server.
    ///
    /// Without administrator access (see ``hasTestServerAccess``) the test
    /// variant cannot be selected; the selector is not even shown then.
    ///
    /// - Parameter serverKind: The server variant to select.
    func select(serverKind: ServerKind) {
        if serverKind == .test, !hasTestServerAccess { return }
        selectedServerKind = serverKind
        toast(String(localized: "Server: \(serverKind.title)"), icon: "server.rack")
    }

    /// Maps any backend/core error to a human sentence for the UI.
    ///
    /// Raw `GRPCCore.RPCError` descriptions ("The operation couldn't be
    /// completed. (GRPCCore.RPCError error 1.)") must never reach the
    /// user: known core codes become localized sentences, everything
    /// else degrades to a generic line (details live in the Protocol
    /// log). `ErrorInfo` texts arriving via `LauncherBackendError.core`
    /// (`code [phase]`) are mapped by their code prefix.
    static func humanErrorText(_ error: Error) -> String {
        if let backendError = error as? LauncherBackendError {
            switch backendError {
            case .unavailable:
                return String(localized: "The local Stardust core is unavailable.")
            case .unsupported:
                return String(localized: "The core does not support this operation yet.")
            case .core(let message):
                return humanCoreMessage(message)
            }
        }
        return humanCoreMessage(errorText(error))
    }

    /// Raw error text without UI-hostile framework descriptions:
    /// RPC-style dumps become their code/message core only.
    private static func errorText(_ error: Error) -> String {
        let text = error.localizedDescription
        if text.contains("GRPCCore") || text.contains("RPCError") {
            return String(localized: "The operation failed. Details are in the Protocol log.")
        }
        return text
    }

    /// Why there is no player list to show, or nil when there are players.
    var playersEmptyText: String? {
        if let message = serverUnavailableText { return message }
        guard let players = server.players else {
            return String(localized: "Server status is unavailable.")
        }
        return players.isEmpty ? String(localized: "Nobody is on the server right now.") : nil
    }

    /// Maps a core error text (code, optionally `code: detail` or
    /// `code [phase]`) to a localized sentence.
    static func humanCoreMessage(_ message: String) -> String {
        let code = message
            .split(separator: " ", maxSplits: 1, omittingEmptySubsequences: true).first
            .map(String.init) ?? message
        let bareCode = code.trimmingCharacters(in: CharacterSet(charactersIn: "[]:"))
        func has(_ needle: String) -> Bool { message.contains(needle) }
        if has("launch.no_session") || has("launch.no_ygg_token") || bareCode == "unauthenticated"
            || bareCode == "unauthorized" || has("modpack.no_token") {
            return String(localized: "Sign-in is required.")
        }
        if has("auth.invalid_code") {
            return String(localized: "Wrong code. Try again.")
        }
        if has("banned") {
            return String(localized: "Server access is restricted.")
        }
        if bareCode == "unavailable" || has("core unavailable") {
            return String(localized: "The local Stardust core is unavailable.")
        }
        if has("download.not_found") {
            return String(localized: "A required file could not be downloaded.")
        }
        if has("http.connect_failed") || has("http.status_5xx") {
            return String(localized: "Could not connect to the server.")
        }
        if has("net.host_not_allowed") {
            return String(localized: "The server blocked a download host.")
        }
        let account: [(String, String)] = [
            ("account.name_taken", String(localized: "This nickname is already taken.")),
            ("account.bad_password", String(localized: "Wrong password.")),
            ("account.invalid_username", String(localized: "3–16 characters: letters, numbers and underscore.")),
            ("account.bad_skin", String(localized: "A skin is a 64×64 or 64×32 PNG up to 256 KB.")),
            ("assets.skin_missing", String(localized: "No skin is set yet.")),
            ("render.failed", String(localized: "The model could not be drawn.")),
        ]
        if let match = account.first(where: { has($0.0) }) { return match.1 }
        if has("launcher.unsafe_to_stop") {
            return String(localized: "Switching design is not safe right now — a game or operation is running.")
        }
        if has("launcher.binary_not_found") {
            return String(localized: "The other launcher design is not installed on this core.")
        }
        if has("launcher.register_refused") || has("launcher.bad_pid") || has("launcher.bad_variant") {
            return String(localized: "The core refused this launcher for a design switch.")
        }
        if has("launch.busy") {
            return String(localized: "The game is already running.")
        }
        if has("already_running") || bareCode == "busy" {
            return String(localized: "Another operation is already running.")
        }
        if message.contains("GRPCCore") || message.contains("RPCError") {
            return String(localized: "The operation failed. Details are in the Protocol log.")
        }
        return bareCode.isEmpty ? message : message
    }

    /// Re-requests the server status (Server screen refresh).
    ///
    /// Demo scenarios (403/silent/partial) play out locally as before;
    /// otherwise the status comes from the backend — in live mode that
    /// is the core's own measurement via GRPC, never a client-side ping.
    /// A 403 stays 403 until the admin side changes; a silent endpoint
    /// recovers on the next successful response.
    func refreshServerData() async {
        if isMock, mockServerMode != .available {
            refreshMockServerScenario()
            return
        }
        await fetchServerStatus(announce: true)
    }

    /// The demo-only endpoint scenarios (403 / silent), keyed off the
    /// launch-time `mockServerMode` rather than the backend.
    private func refreshMockServerScenario() {
        switch serverEndpointState {
        case .forbidden:
            toast(String(localized: "Server data unavailable"), icon: "exclamationmark.circle")
        case .unreachable:
            silentRetryCount += 1
            if silentRetryCount >= 2 {
                serverEndpointState = .available
                server = SampleData.server
                testServer = SampleData.testServer
                toast(String(localized: "Ping refreshed"), icon: "arrow.clockwise")
            } else {
                toast(String(localized: "No connection to the server"), icon: "wifi.slash")
            }
        case .available:
            toast(String(localized: "Ping refreshed"), icon: "arrow.clockwise")
        }
    }

    /// Keeps ping and players current while the window is open. The core
    /// caches the status, so the server sees one request per 5 s at most.
    func pollServerStatus() async {
        guard !isMock else { return }
        while !Task.isCancelled {
            await fetchServerStatus(announce: false)
            try? await Task.sleep(for: .seconds(5))
        }
    }

    /// Fetches the backend's server-status snapshot and maps it onto the
    /// view model (also used at connect time, without the toast).
    func fetchServerStatus(announce: Bool) async {
        do {
            let snapshot = try await backend.serverStatus()
            serverFailures = 0
            applyServerSnapshot(snapshot)
            if announce {
                toast(String(localized: "Ping refreshed"), icon: "arrow.clockwise")
            }
        } catch {
            if Self.isForbiddenServerError(error) {
                serverEndpointState = .forbidden
                server = .empty
            } else {
                serverEndpointState = .unreachable
                // One missed poll keeps the last numbers on screen.
                serverFailures += 1
                if !isMock, serverFailures >= 3 { server = .empty }
            }
            if announce, let text = serverEndpointState.unavailableText {
                toast(text, icon: "exclamationmark.circle")
            }
        }
    }

    /// Applies a backend snapshot: a non-empty unavailable reason is the
    /// honest 403-equivalent (no metrics at all); otherwise only the
    /// fields the core sent are kept — absent stays absent.
    private func applyServerSnapshot(_ snapshot: ServerStatusSnapshot) {
        if !snapshot.unavailableReason.isEmpty {
            serverEndpointState = .forbidden
            server = .empty
            return
        }
        serverEndpointState = .available
        server = ServerStatus(
            isOnline: snapshot.online ?? (snapshot.playersOnline != nil || snapshot.pingMs != nil),
            host: "",
            players: snapshot.playersOnline != nil ? snapshot.playerNames : nil,
            maxPlayers: snapshot.playersMax,
            pingMs: snapshot.pingMs,
            tps: snapshot.tps,
            mspt: snapshot.mspt,
            rssMB: snapshot.rssMB,
            uptime: snapshot.uptime)
    }

    /// Whether an error reads as the endpoint refusing us (403-style):
    /// the core answers such cases with an unauthorized RPC status.
    private static func isForbiddenServerError(_ error: Error) -> Bool {
        let text = "\(error)"
        return text.contains("unauthenticated") || text.contains("unauthorized")
            || text.contains("permission_denied") || text.contains("PERMISSION_DENIED")
    }

    /// Whether `name` is a legal player name (3–16 letters, digits, `_`).
    static func isValidPlayerName(_ name: String) -> Bool {
        (3...16).contains(name.count)
            && name.allSatisfy { $0.isLetter || $0.isNumber || $0 == "_" }
    }

    /// Downloads or removes a shader pack.
    ///
    /// - Parameter id: The identifier of the shader.
    func toggleShader(_ id: UUID) {
        guard let index = shaders.firstIndex(where: { $0.id == id }) else { return }
        shaders[index].isInstalled.toggle()
        toast(
            shaders[index].isInstalled
                ? String(localized: "Shader installed")
                : String(localized: "Shader removed"),
            icon: "sparkles"
        )
    }

    /// Downloads or removes a resource pack.
    ///
    /// - Parameter id: The identifier of the pack.
    func toggleResourcePack(_ id: UUID) {
        guard let index = resourcePacks.firstIndex(where: { $0.id == id }) else { return }
        resourcePacks[index].isInstalled.toggle()
        toast(
            resourcePacks[index].isInstalled
                ? String(localized: "Resource pack installed")
                : String(localized: "Resource pack removed"),
            icon: "paintpalette"
        )
    }

    /// Marks every news post as read.
    func markAllNewsRead() {
        for index in news.indices { news[index].isRead = true }
        toast(String(localized: "News marked as read"))
    }

    /// Opens the update sheet, or confirms that the app is current.
    func checkUpdates() {
        guard isMock else { return }
        if updateAvailable {
            activeSheet = .update
        } else {
            toast(String(localized: "No updates available"), icon: "checkmark.seal.fill")
        }
    }

    /// Completes the demo update flow.
    func installUpdate() {
        updateAvailable = false
        activeSheet = nil
        toast(String(localized: "Launcher updated to \(updateVersion)"), icon: "arrow.down.circle.fill")
    }

    /// Handles a `stardust://` deep link.
    ///
    /// Supported hosts are `play` (start the game) and `logs` (open the log
    /// viewer); unknown links are ignored.
    ///
    /// - Parameter url: The opened URL.
    func handle(_ url: URL) {
        guard url.scheme == "stardust" else { return }
        switch url.host {
        case "play": play()
        case "logs": route = .logs
        default: break
        }
    }
}
