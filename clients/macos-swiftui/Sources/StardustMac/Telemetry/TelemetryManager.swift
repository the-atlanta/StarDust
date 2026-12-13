import Foundation
import StardustClient

/// C-function entry point for the chained uncaught-exception handler.
/// Kept as a free function so it can be installed as an
/// `NSUncaughtExceptionHandler`; all it does is enqueue.
private func telemetryUncaughtExceptionHandler(_ exception: NSException) {
    TelemetryManager.handleUncaughtException(exception)
}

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

    /// The process-global manager, if started.
    static var shared: TelemetryManager? {
        sharedLock.lock()
        defer { sharedLock.unlock() }
        return sharedBox.instance
    }

    /// Process-global manager; a second `start` returns the existing one.
    /// Also installs the uncaught-exception handler (once) routing
    /// NSExceptions into the manager queue.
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
        installUncaughtExceptionHandler()
        return instance
    }

    // MARK: - Uncaught NSException routing

    private final class ExceptionHandlerBox: @unchecked Sendable {
        var installed = false
        var previous: NSUncaughtExceptionHandler?
    }

    private static let exceptionHandlerBox = ExceptionHandlerBox()
    private static let exceptionHandlerLock = NSLock()

    /// Install `telemetryUncaughtExceptionHandler` once, chaining any
    /// previously installed handler. Signal-based crashes (SIGSEGV etc.
    /// from native code) are deliberately NOT handled here: installing
    /// sigaction handlers from Swift would need async-signal-safe
    /// trampolines; that path remains SentryCrash's when Rustrak is
    /// active and is uncaptured in HyperDX/off modes (documented
    /// limitation).
    static func installUncaughtExceptionHandler() {
        exceptionHandlerLock.lock()
        guard !exceptionHandlerBox.installed else {
            exceptionHandlerLock.unlock()
            return
        }
        exceptionHandlerBox.installed = true
        exceptionHandlerBox.previous = NSGetUncaughtExceptionHandler()
        exceptionHandlerLock.unlock()
        NSSetUncaughtExceptionHandler(telemetryUncaughtExceptionHandler)
    }

    /// Route one uncaught exception into the manager queue (enqueue
    /// only), then chain the previously installed handler, if any.
    /// `routingTo` lets tests exercise this path without crashing.
    static func handleUncaughtException(
        _ exception: NSException,
        routingTo manager: TelemetryManager? = nil
    ) {
        let target = manager ?? shared
        target?.submitUncaughtException(exception)
        exceptionHandlerLock.lock()
        let previous = exceptionHandlerBox.previous
        exceptionHandlerLock.unlock()
        previous?(exception)
    }

    private func submitUncaughtException(_ exception: NSException) {
        let captured = CapturedTelemetryError(
            typeName: Self.errorTypeToken(exception.name.rawValue),
            message: exception.reason ?? exception.description,
            stacktrace: Self.truncateLineBoundary(
                exception.callStackSymbols.joined(separator: "\n"), maxChars: 8192),
            context: "uncaughtException")
        submit(.error(captured))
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

    init(
        config: TelemetryConfig,
        component: String = "swiftui",
        hyperdxReporter: (any TelemetryReporter)? = nil,
        rustrakReporter: (any TelemetryReporter)? = nil
    ) {
        self.config = config
        self.component = component
        self.hyperdxReporter = hyperdxReporter
            ?? Self.buildHyperDxReporter(config: config, component: component)
        self.rustrakReporter = rustrakReporter
            ?? Self.buildRustrakReporter(config: config, component: component)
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

    /// Synchronous bounded flush for termination paths: runs the async
    /// flush on a detached task and waits up to `timeout` for it. Used
    /// by the app's `willTerminate` observer.
    func flushSync(timeout: TimeInterval = 2) {
        let semaphore = DispatchSemaphore(value: 0)
        Task.detached { [self] in
            await flush(timeout: timeout)
            semaphore.signal()
        }
        _ = semaphore.wait(timeout: .now() + timeout)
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
            let interval = TelemetryConfig.clampedRecheckInterval(config.recheckInterval)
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

    // Call-site capture helpers live in Telemetry.swift (extension).
}
