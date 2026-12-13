import Foundation
import StardustClient

/// One queued event; the dispatcher sends these to the active reporter.
private enum CapturedEvent: Sendable {
    case error(CapturedTelemetryError)
    case message(level: TelemetryLogLevel, target: String, message: String)
}

/// Telemetry manager: owns the reporters and the bounded event queue.
/// `capture_*` only enqueues (bounded, drop-oldest); a background
/// dispatcher `Task` sends events to the active reporter, and in auto
/// mode a background probe `Task` selects the backend (init never probes
/// synchronously). Mirror of Rust `manager.rs` + `queue.rs` + `probe.rs`.
final class TelemetryManager: @unchecked Sendable {
    /// Maximum queued events (drop-oldest beyond this).
    static let queueCapacity = 256

    private final class SharedBox: @unchecked Sendable {
        var instance: TelemetryManager?
    }

    private static let sharedBox = SharedBox()
    private static let sharedLock = NSLock()

    /// Process-global manager; a second `start` returns the existing one.
    @discardableResult
    static func start(
        config: TelemetryConfig = .fromEnvironment(),
        component: String = "swiftui"
    ) -> TelemetryManager {
        sharedLock.lock()
        defer { sharedLock.unlock() }
        if let existing = sharedBox.instance { return existing }
        let instance = TelemetryManager(config: config, component: component)
        sharedBox.instance = instance
        return instance
    }

    let config: TelemetryConfig
    let component: String

    private let hyperdxReporter: (any TelemetryReporter)?
    private let rustrakReporter: (any TelemetryReporter)?

    private let lock = NSLock()
    private var current: TelemetryBackend
    private var queue: [CapturedEvent] = []
    private var inFlight = false

    private let signalContinuation: AsyncStream<Void>.Continuation
    private let stream: AsyncStream<Void>
    private var dispatcherTask: Task<Void, Never>?
    private var probeTask: Task<Void, Never>?

    init(config: TelemetryConfig, component: String = "swiftui") {
        self.config = config
        self.component = component
        hyperdxReporter = Self.buildHyperDxReporter(config: config, component: component)
        rustrakReporter = Self.buildRustrakReporter(config: config, component: component)
        switch config.backend {
        case .hyperdx where hyperdxReporter != nil:
            current = .hyperdx
        case .rustrak where rustrakReporter != nil:
            current = .rustrak
        default:
            current = .off
        }
        var continuation: AsyncStream<Void>.Continuation!
        stream = AsyncStream { continuation = $0 }
        signalContinuation = continuation
        dispatcherTask = Task.detached(priority: .utility) { [weak self] in
            guard let self else { return }
            for await _ in stream {
                drainQueue()
            }
        }
        if config.backend == .auto {
            probeTask = Task.detached(priority: .utility) { [weak self] in
                await self?.runProbeLoop()
            }
        }
    }

    /// The backend currently selected (diagnostic API).
    var currentBackend: TelemetryBackend {
        lock.lock()
        defer { lock.unlock() }
        return current
    }

    /// Number of queued (not yet dispatched) events.
    var queuedEventCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return queue.count
    }

    func captureError(_ error: Error, context: String) {
        guard config.backend != .off else { return }
        // Type/message/backtrace are captured here, at the call site.
        submit(.error(Self.capturedError(from: error, context: context)))
    }

    func captureMessage(level: TelemetryLogLevel, target: String, message: String) {
        guard level >= config.logThreshold else { return }
        submit(.message(level: level, target: target, message: message))
    }

    /// Wait (up to `timeout`) for the queue to drain and any in-flight
    /// event to finish sending, then flush the current reporter.
    func flush(timeout: TimeInterval) async {
        let deadline = Date().addingTimeInterval(timeout)
        while !isDrained && Date() < deadline && !Task.isCancelled {
            try? await Task.sleep(nanoseconds: 5_000_000)
        }
        if let reporter = reporterForCurrent() {
            let remaining = max(0, deadline.timeIntervalSinceNow)
            reporter.flush(timeout: remaining)
        }
    }

    // MARK: - Queue submission

    private func submit(_ event: CapturedEvent) {
        guard config.backend != .off else { return }
        lock.lock()
        if queue.count >= Self.queueCapacity {
            queue.removeFirst()
        }
        queue.append(event)
        lock.unlock()
        signalContinuation.yield(())
    }

    private func drainQueue() {
        while true {
            lock.lock()
            guard let reporter = reporterForCurrentLocked(), !queue.isEmpty else {
                lock.unlock()
                return
            }
            let event = queue.removeFirst()
            inFlight = true
            lock.unlock()
            switch event {
            case .error(let captured):
                reporter.captureError(captured)
            case .message(let level, let target, let message):
                reporter.captureMessage(level: level, target: target, message: message)
            }
            lock.lock()
            inFlight = false
            lock.unlock()
        }
    }

    private var isDrained: Bool {
        lock.lock()
        defer { lock.unlock() }
        return queue.isEmpty && !inFlight
    }

    private func reporterForCurrent() -> (any TelemetryReporter)? {
        lock.lock()
        defer { lock.unlock() }
        return reporterForCurrentLocked()
    }

    private func reporterForCurrentLocked() -> (any TelemetryReporter)? {
        switch current {
        case .hyperdx: hyperdxReporter
        case .rustrak: rustrakReporter
        case .auto, .off: nil
        }
    }

    /// A probed-alive backend with no constructed reporter falls back
    /// (Rust `Inner::effective`).
    private func effective(_ next: TelemetryBackend, rustrakAlive: Bool) -> TelemetryBackend {
        switch next {
        case .hyperdx where hyperdxReporter == nil:
            return rustrakAlive && rustrakReporter != nil ? .rustrak : .off
        case .rustrak where rustrakReporter == nil:
            return .off
        default:
            return next
        }
    }

    /// Apply one probe result under the lock; returns whether the backend
    /// switched and whether the first-probe noop warning should be logged.
    private func applyProbeResult(
        _ next: TelemetryBackend, firstProbe: Bool
    ) -> (switched: Bool, firstNoopWarning: Bool) {
        lock.lock()
        defer { lock.unlock() }
        let firstNoopWarning = firstProbe && next == .off
        let switched = current != next
        if switched {
            current = next
        }
        return (switched, firstNoopWarning)
    }

    private func logBackendSwitch(_ backend: TelemetryBackend, firstNoopWarning: Bool) {
        let message = firstNoopWarning
            ? "telemetry: backend -> noop (hyperdx and rustrak unavailable, queueing events)"
            : "telemetry: backend -> \(backend.activeName)"
        ClientLogStore.shared.append(
            source: .launcher,
            level: firstNoopWarning ? .warn : .info,
            target: "telemetry",
            message: message)
    }

    private func runProbeLoop() async {
        var firstProbe = true
        while !Task.isCancelled {
            let hyperdxAlive = await TelemetryProbe.probeHyperDx(config: config)
            let rustrakAlive = await TelemetryProbe.probeRustrak(config: config)
            let next = effective(
                TelemetrySelector.nextBackend(
                    mode: .auto, current: currentBackend,
                    hyperdxAlive: hyperdxAlive, rustrakAlive: rustrakAlive),
                rustrakAlive: rustrakAlive)
            let (switched, firstNoopWarning) = applyProbeResult(next, firstProbe: firstProbe)
            if firstNoopWarning {
                logBackendSwitch(.off, firstNoopWarning: true)
            }
            if switched {
                logBackendSwitch(next, firstNoopWarning: false)
                signalContinuation.yield(())
            }
            firstProbe = false
            let interval = max(0, config.recheckInterval)
            try? await Task.sleep(nanoseconds: UInt64(interval * 1_000_000_000))
        }
    }

    // MARK: - Reporter construction

    private static func buildHyperDxReporter(
        config: TelemetryConfig, component: String
    ) -> (any TelemetryReporter)? {
        guard let endpoint = config.hyperdxEndpoint, let apiKey = config.hyperdxApiKey else {
            return nil
        }
        return HyperDxReporter(endpoint: endpoint, apiKey: apiKey, component: component)
    }

    private static func buildRustrakReporter(
        config: TelemetryConfig, component: String
    ) -> (any TelemetryReporter)? {
        guard let dsn = config.rustrakDsn else { return nil }
        return RustrakReporter(dsn: dsn, component: component, threshold: config.logThreshold)
    }

    // MARK: - Call-site error capture

    static func capturedError(from error: Error, context: String) -> CapturedTelemetryError {
        let typeName = errorTypeToken(String(describing: type(of: error)))
        let message = (error as? LocalizedError)?.errorDescription ?? String(describing: error)
        let backtrace = truncateLineBoundary(
            Thread.callStackSymbols.joined(separator: "\n"), maxChars: 8192)
        return CapturedTelemetryError(
            typeName: typeName, message: message, stacktrace: backtrace, context: context)
    }

    /// First token of the Debug/type rendering before space/`(`/`{`,
    /// truncated to 128 chars; `"Error"` when empty (Rust `error_type_token`).
    static func errorTypeToken(_ debug: String) -> String {
        let trimmed = debug.trimmingCharacters(in: .whitespaces)
        let end = trimmed.firstIndex { $0 == " " || $0 == "(" || $0 == "{" } ?? trimmed.endIndex
        let token = String(trimmed[..<end]).trimmingCharacters(in: .whitespaces)
        guard !token.isEmpty else { return "Error" }
        return truncateChars(token, maxChars: 128)
    }

    static func truncateChars(_ text: String, maxChars: Int) -> String {
        guard text.count > maxChars else { return text }
        return String(text.prefix(maxChars))
    }

    /// Truncate to at most `maxChars`, cut back to the last newline so a
    /// backtrace is never split mid-line (Rust `truncate_line_boundary`).
    static func truncateLineBoundary(_ text: String, maxChars: Int) -> String {
        guard text.count > maxChars else { return text }
        let truncated = truncateChars(text, maxChars: maxChars)
        if let newline = truncated.lastIndex(of: "\n") {
            return String(truncated[..<newline])
        }
        return truncated
    }
}
