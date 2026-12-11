import Darwin
import Foundation
import StardustClient

/// Core supervisor actions (see the policy in `connect()`):
/// probe-first, spawn detached only when dead, restart
/// automatically only when safe, otherwise offer to the user.
extension AppState {

    /// Trace-level protocol log (below debug): full supervisor
    /// detail for the core-down diagnostics and the Logs trace view.
    func traceLog(_ message: String) {
        ClientLogStore.shared.append(
            source: .protocol, level: .trace, target: "core", message: message)
    }

    /// The protocol version this client speaks (`stardust.core.v1`).
    static let supportedProtocolVersion = "1"

    /// What the supervisor should do next, from one probe result.
    /// Pure decision table (unit-tested): auto-restart only when the
    /// core is dead or reported safe; anything unsafe needs the user.
    enum SupervisorAction: Equatable {
        case connect
        case spawn
        case retryProbe
        case restartSafe
        case offerForceReload
        case giveUp
    }

    static func supervisorDecision(
        connected: Bool, safeToStop: Bool, protocolOK: Bool,
        portBusy: Bool, spawnedAlready: Bool, attemptsLeft: Bool
    ) -> SupervisorAction {
        if connected {
            if protocolOK { return .connect }
            return safeToStop ? .restartSafe : .offerForceReload
        }
        if portBusy {
            // Something holds the port but does not answer: exhaust
            // all probes first; only then offer the force reload.
            return attemptsLeft ? .retryProbe : .offerForceReload
        }
        if !spawnedAlready { return .spawn }
        return attemptsLeft ? .retryProbe : .giveUp
    }

    /// One probe round: version + health + safe-to-stop verdict.
    enum Probe {
        case connected(CoreVersion, safe: Bool)
        case unreachable(String)
    }

    func probeOnce() async -> Probe {
        do {
            async let version = backend.version()
            async let ready = backend.health()
            let (currentVersion, serving) = try await (version, ready)
            guard serving else { return .unreachable("health serving=false") }
            let safe = (try? await backend.safeToStop()) ?? false
            return .connected(currentVersion, safe: safe)
        } catch {
            return .unreachable(Self.humanErrorText(error))
        }
    }

    /// Presents the force-reload offer: floating toast now, inbox
    /// record until the user acts (buttons stay available in the
    /// notifications panel after the toast slides away).
    func presentForceReloadOffer() {
        // One pending offer per outage: repeat cycles only re-float
        // the toast, never duplicate the record or the log line.
        // The float expiry lives here in AppState (not in any view
        // task), so the lifetime is identical on every screen.
        forceReloadGeneration += 1
        let generation = forceReloadGeneration
        let isNewOffer = !forceReloadOffer
        forceReloadOffer = true
        forceReloadToastVisible = true
        if isNewOffer {
            appendNotification(AppNotification(
                text: String(localized: "The core is not responding safely. Force reload it?"),
                icon: "exclamationmark.triangle.fill", isForceReload: true))
            ClientLogStore.shared.append(
                source: .protocol, level: .warn, target: "core",
                message: "force reload offered to user")
        }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(Self.toastFloatSeconds))
            guard let self, self.forceReloadGeneration == generation else { return }
            self.forceReloadToastVisible = false
        }
    }

    func clearForceReloadOffer() {
        forceReloadGeneration += 1
        forceReloadOffer = false
        forceReloadToastVisible = false
        notifications.removeAll { $0.isForceReload }
    }

    /// Cancels further connection attempts (connecting splash).
    func cancelConnect() {
        connectCancelRequested = true
        ClientLogStore.shared.append(
            source: .launcher, level: .info, target: "app",
            message: "connection attempts cancelled by user")
    }

    /// User-confirmed force reload (toast button): SIGTERM first,
    /// brief wait, SIGKILL only if still alive — every step logged
    /// to the Protocol source. Then spawn + reconnect.
    func forceReloadCore() {
        clearForceReloadOffer()
        toast(String(localized: "Force reloading core…"))
        Task {
            await terminateCoreOnPort()
            _ = spawnCoreIfMissing()
            didConnect = false
            await connect()
        }
    }

    /// The user declined the force-reload offer: touch nothing.
    func declineForceReload() {
        clearForceReloadOffer()
        ClientLogStore.shared.append(
            source: .protocol, level: .warn, target: "core",
            message: "force reload declined by user; core left untouched")
    }

    /// PIDs listening on the core port. The app is sandboxed, so
    /// spawning lsof may be denied — best effort only. (Follow-up:
    /// the core reporting its pid in HealthStatus would make this
    /// exact; see handoff.)
    func pidsOnCorePort() -> [pid_t] {
        let process = Process()
        process.executableURL = URL(filePath: "/usr/sbin/lsof")
        process.arguments = ["-tiTCP:\(Self.corePort)", "-sTCP:LISTEN"]
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        guard (try? process.run()) != nil else { return [] }
        process.waitUntilExit()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        let text = String(data: data, encoding: .utf8) ?? ""
        return text.split(separator: "\n").compactMap { Int32($0) }
    }

    /// Whether anything accepts TCP on the core port. Sandbox-safe
    /// (plain localhost connect, no subprocess): a successful connect
    /// with failed gRPC probes means a hung/foreign listener — the
    /// unsafe path that must go through the user offer.
    func portBusy() -> Bool {
        let fd = Darwin.socket(AF_INET, SOCK_STREAM, IPPROTO_TCP)
        guard fd >= 0 else { return false }
        defer { Darwin.close(fd) }
        var hints = addrinfo()
        hints.ai_family = AF_INET
        hints.ai_socktype = SOCK_STREAM
        var resolved: UnsafeMutablePointer<addrinfo>?
        guard Darwin.getaddrinfo("127.0.0.1", String(Self.corePort), &hints, &resolved) == 0,
              let head = resolved else { return false }
        defer { Darwin.freeaddrinfo(resolved) }
        // 400ms connect timeout via select on a non-blocking socket.
        let flags = Darwin.fcntl(fd, F_GETFL, 0)
        _ = Darwin.fcntl(fd, F_SETFL, flags | O_NONBLOCK)
        let result = Darwin.connect(fd, head.pointee.ai_addr, head.pointee.ai_addrlen)
        if result == 0 { return true }
        guard errno == EINPROGRESS else { return false }
        Darwin.usleep(400_000)
        var error: Int32 = 0
        var length = socklen_t(MemoryLayout<Int32>.size)
        let rc = Darwin.getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &length)
        return rc == 0 && error == 0
    }

    /// The configured core port (matches GRPCLauncherBackend default).
    private static var corePort: UInt16 { AppEnvironment.current.corePort }

    /// Terminates whatever listens on the core port: SIGTERM, short
    /// grace poll, SIGKILL only if still alive. Callers must apply
    /// the policy first (safe core, or explicit user confirmation).
    func terminateCoreOnPort() async {
        let pids = pidsOnCorePort()
        if pids.isEmpty {
            ClientLogStore.shared.append(
                source: .protocol, level: .warn, target: "core",
                message: "could not locate core pid on port \(Self.corePort) inside the sandbox; not terminating anything")
            return
        }
        for pid in pids {
            ClientLogStore.shared.append(
                source: .protocol, level: .warn, target: "core",
                message: "sending SIGTERM to core pid \(pid)")
            _ = Darwin.kill(pid, SIGTERM)
        }
        // Grace period: poll until the port frees up (max ~2s).
        for _ in 0..<10 {
            if pidsOnCorePort().isEmpty { return }
            try? await Task.sleep(for: .milliseconds(200))
        }
        for pid in pidsOnCorePort() {
            ClientLogStore.shared.append(
                source: .protocol, level: .warn, target: "core",
                message: "core pid \(pid) still alive — sending SIGKILL")
            _ = Darwin.kill(pid, SIGKILL)
        }
    }

}
