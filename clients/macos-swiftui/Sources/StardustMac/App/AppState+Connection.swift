import Darwin
import Foundation
import StardustClient

/// Connection lifecycle: reaching the core, loading the managed
/// build, server status and achievements.
extension AppState {

    /// Connects to the core and loads the managed build.
    ///
    /// Failing connections leave ``coreError`` set and can be retried by
    /// calling the method again.
    func connect() async {
        guard !didConnect else { return }
        didConnect = true
        isConnecting = true
        defer { isConnecting = false }
        coreError = nil
        ClientLogStore.shared.append(
            source: .launcher, level: .info, target: "app",
            message: "connecting to core (mock=\(isMock))")
        let endpoint = (backend as? GRPCLauncherBackend).map { "127.0.0.1:\($0.port)" } ?? "mock in-process"
        let appDir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?.path ?? "?"
        traceLog("connect start: endpoint=\(endpoint) mock=\(isMock) data_dir.app=\(appDir)")
        // Supervisor policy (owner directive): the core is an
        // independent process. Probe first — an already-running core
        // (started by anyone) is used as-is and never counted as
        // ours. Only when nothing answers do we spawn a detached
        // core (it survives this launcher closing; we never kill it
        // on quit). A core is restarted automatically ONLY when it
        // is dead or reported safe_to_stop; a hung/unsafe core is
        // never touched — the user gets a force-reload offer instead.
        connectCancelRequested = false
        var spawned = false
        var restarted = false
        var connected = false
        var lastError: Error?
        var cycleAttempt = 0
        var pendingVersion: CoreVersion?
        for attempt in 1...3 {
            if connectCancelRequested { break }
            cycleAttempt = attempt
            connectAttempt = attempt
            totalConnectAttempts += 1
            traceLog("probe attempt \(attempt): version+health+safeToStop -> \(endpoint)")
            switch await probeOnce() {
            case .connected(let version, let safe):
                coreSafeToStop = safe
                let protocolOK = version.protocolVersion == Self.supportedProtocolVersion
                traceLog("probe attempt \(attempt): connected core=\(version.core) protocol=\(version.protocolVersion) safe=\(safe) protocolOK=\(protocolOK)")
                switch Self.supervisorDecision(
                    connected: true, safeToStop: safe, protocolOK: protocolOK,
                    portBusy: true, spawnedAlready: spawned, attemptsLeft: attempt < 3)
                {
                case .connect:
                    pendingVersion = version
                    coreError = nil
                    forceReloadOffer = false
                    connected = true
                    ClientLogStore.shared.append(
                        source: .protocol, level: .info, target: "core",
                        message: "connected on attempt \(attempt) of 3 (total \(totalConnectAttempts), safe=\(safe))")
                case .restartSafe:
                    restarted = true
                    ClientLogStore.shared.append(
                        source: .protocol, level: .warn, target: "core",
                        message: "protocol mismatch (core=\(version.protocolVersion)); safe to stop — restarting")
                    await terminateCoreOnPort()
                    spawned = spawnCoreIfMissing()
                case .offerForceReload:
                    presentForceReloadOffer()
                    coreError = String(localized: "Core protocol mismatch")
                    ClientLogStore.shared.append(
                        source: .protocol, level: .warn, target: "core",
                        message: "protocol mismatch and core is unsafe — offering force reload")
                    didConnect = false
                    return
                default:
                    break
                }
            case .unreachable(let reason):
                traceLog("probe attempt \(attempt): unreachable — \(reason)")
                lastError = LauncherBackendError.unavailable
                ClientLogStore.shared.append(
                    source: .protocol, level: .warn, target: "core",
                    message: "probe attempt \(attempt) failed")
                let busy = portBusy()
                let action = Self.supervisorDecision(
                    connected: false, safeToStop: false, protocolOK: false,
                    portBusy: busy, spawnedAlready: spawned, attemptsLeft: attempt < 3)
                traceLog("decision attempt \(attempt): \(action) (portBusy=\(busy) spawned=\(spawned))")
                switch action {
                case .offerForceReload:
                    presentForceReloadOffer()
                    coreError = Self.humanErrorText(LauncherBackendError.unavailable)
                    didConnect = false
                    return
                case .spawn:
                    spawned = spawnCoreIfMissing() || spawned
                case .retryProbe, .giveUp:
                    break
                default:
                    break
                }
                if attempt < 3 {
                    traceLog("backoff before attempt \(attempt + 1) (cancel-aware slices)")
                    // Backoff in short slices so Cancel stays responsive.
                    for _ in 0..<(attempt * 8) {
                        if connectCancelRequested { break }
                        try? await Task.sleep(for: .milliseconds(250))
                    }
                }
            }
            if connected { break }
            _ = restarted
        }
        if connected, let version = pendingVersion {
            // Brief status on the splash before the one-shot
            // transition to Home (no half-rendered main UI).
            connectSuccessMessage = String(
                localized: "Connected (attempt \(cycleAttempt) of 3)")
            try? await Task.sleep(for: .milliseconds(800))
            coreVersion = version
            connectSuccessMessage = nil
        }
        if !connected {
            coreVersion = nil
            if coreError == nil, let lastError {
                coreError = Self.humanErrorText(lastError)
            }
            if coreError == nil {
                coreError = Self.humanErrorText(LauncherBackendError.unavailable)
            }
            ClientLogStore.shared.append(
                source: .launcher, level: .warn, target: "app",
                message: "core unavailable: \(coreError ?? "?")")
            didConnect = false
            return
        }
        // Adopt this process in the core's launcher supervisor so a
        // design switch can stop exactly this launcher (best effort:
        // cores without LauncherService refuse, which is fine).
        await registerSelfWithCore()
        session = try? await backend.session()
        if let current = session, current.authenticated, let name = current.username {
            account.username = name
        }
        launchBuild = try? await backend.build()
        liveMods = (try? await backend.modChoices()) ?? []
        await fetchNews()
        if !isMock || mockServerMode == .available {
            await fetchServerStatus(announce: false)
        }
        await fetchAchievements()
        await ingestClientLogs()
    }

    /// Reconnection from the core-down splash: reset the one-shot
    /// guard and run the full probe/spawn/backoff cycle again.
    func retryConnect() {
        didConnect = false
        Task { await connect() }
    }

    /// Spawns a detached core from a known location if one exists.
    /// The child is never waited on or terminated: when this launcher
    /// quits, the core keeps running (it is not ours to kill).
    /// - Returns: whether a process was spawned.
    func spawnCoreIfMissing() -> Bool {
        // Only the real gRPC transport may spawn a real core; fakes
        // and the mock must never launch processes.
        // Tests must not launch the developer's real core either.
        guard backend is GRPCLauncherBackend, NSClassFromString("XCTestCase") == nil else { return false }
        for candidate in Self.coreBinaryCandidates {
            traceLog("core candidate \(candidate): exists=\(FileManager.default.isExecutableFile(atPath: candidate))")
        }
        for candidate in Self.coreBinaryCandidates
        where FileManager.default.isExecutableFile(atPath: candidate) {
            let process = Process()
            process.executableURL = URL(filePath: candidate)
            do {
                try process.run()
                ClientLogStore.shared.append(
                    source: .protocol, level: .info, target: "core",
                    message: "spawned detached core at \(candidate)")
                return true
            } catch {
                ClientLogStore.shared.append(
                    source: .protocol, level: .warn, target: "core",
                    message: "core spawn failed at \(candidate): \(error.localizedDescription)")
            }
        }
        ClientLogStore.shared.append(
            source: .protocol, level: .warn, target: "core",
            message: "no core binary in known locations")
        return false
    }

    /// Known core binary locations, most-specific first.
    private static var coreBinaryCandidates: [String] {
        var paths = [
            Bundle.main.path(forResource: "stardust-core", ofType: nil) ?? "",
            "/Applications/StardustCore/stardust-core",
            "/usr/local/bin/stardust-core",
        ]
        #if DEBUG
        paths.append("/Volumes/Projects/stardust-mitsuki-kagamin/target/release/stardust-core")
        #endif
        return paths.filter { !$0.isEmpty }
    }

    /// Loads the settings stored by the core.
    func loadSettings() async {
        do {
            coreSettings = try await backend.settings()
            settingsError = nil
        } catch {
            settingsError = Self.humanErrorText(error)
        }
    }

}
