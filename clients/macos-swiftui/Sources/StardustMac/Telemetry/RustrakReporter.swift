import Foundation
import Sentry
import StardustClient

/// Reporter posting Sentry-protocol events to a Rustrak DSN via
/// sentry-cocoa. There is exactly one process-global `SentrySDK.start`
/// (guarded, started lazily on first use so modes that never route to
/// Rustrak never install Sentry's global handlers). Mirror of Rust
/// `rustrak.rs`, adapted to sentry-cocoa's global-start model.
///
/// Start/capture ordering: `SentrySDK.start` installs its hub
/// asynchronously on the main queue (verified in sentry-cocoa sources),
/// so a capture issued immediately after start can be silently dropped
/// by a hub whose client is still nil. To make loss impossible, the
/// start block and every capture action are dispatched onto the same
/// serial work queue (main queue in production) in call order, and a
/// capture action only runs once `SentrySDK.isEnabled` reports the hub
/// installed — otherwise it re-queues itself behind the hub-install
/// block. The started flag is recorded only after the starter returns.
final class RustrakReporter: TelemetryReporter, @unchecked Sendable {
    /// Process-wide start state (injectable for tests).
    final class StartState: @unchecked Sendable {
        enum Claim {
            case claimed
            case alreadyMine
            case conflict
        }

        private let lock = NSLock()
        private var requested: (dsn: String, thresholdRaw: UInt)?
        private var completedFlag = false

        func claim(dsn: String, thresholdRaw: UInt) -> Claim {
            lock.lock()
            defer { lock.unlock() }
            guard let requested else {
                self.requested = (dsn, thresholdRaw)
                return .claimed
            }
            if requested.dsn == dsn && requested.thresholdRaw == thresholdRaw {
                return .alreadyMine
            }
            return .conflict
        }

        func markCompleted() {
            lock.lock()
            completedFlag = true
            lock.unlock()
        }
    }

    private static let sharedState = StartState()

    private let dsn: String
    private let component: String
    private let threshold: SentryLevel
    private let starter: () -> Void
    private let enabledCheck: () -> Bool
    private let captureAction: (Event, @escaping (Scope) -> Void) -> Void
    private let flushAction: (TimeInterval) -> Void
    private let workQueue: DispatchQueue
    private let state: StartState

    private let lock = NSLock()
    private var warnedAboutMismatch = false

    /// Build a reporter bound to `dsn`; `nil` when the DSN is malformed
    /// (Rust rejects unparseable DSNs the same way). The seams
    /// (`starter`, `enabledCheck`, `captureAction`, `flushAction`,
    /// `workQueue`, `state`) exist for tests; production defaults use
    /// the real Sentry SDK on the main queue.
    init?(
        dsn: String,
        component: String,
        threshold: TelemetryLogLevel,
        starter: (() -> Void)? = nil,
        enabledCheck: (() -> Bool)? = nil,
        captureAction: ((Event, @escaping (Scope) -> Void) -> Void)? = nil,
        flushAction: ((TimeInterval) -> Void)? = nil,
        workQueue: DispatchQueue = .main,
        state: StartState = RustrakReporter.sharedState
    ) {
        guard Self.isValidDSN(dsn) else { return nil }
        self.dsn = dsn
        self.component = component
        let sentryThreshold = Self.sentryLevel(threshold)
        self.threshold = sentryThreshold
        self.enabledCheck = enabledCheck ?? { SentrySDK.isEnabled }
        self.captureAction = captureAction ?? { event, block in
            SentrySDK.capture(event: event, block: block)
        }
        self.flushAction = flushAction ?? { timeout in
            SentrySDK.flush(timeout: timeout)
        }
        self.workQueue = workQueue
        self.state = state
        if let starter {
            self.starter = starter
        } else {
            let thresholdRawValue = sentryThreshold.rawValue
            let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.0.0"
            let environment = sentryThreshold == .debug ? "obt" : "production"
            self.starter = {
                SentrySDK.start { options in
                    options.dsn = dsn
                    options.releaseName = "\(component)@\(version)"
                    options.environment = environment
                    options.sendDefaultPii = false
                    options.tracesSampleRate = 0
                    // The manager owns NSException capture (single path
                    // into the queue); SentryCrash must not double-report
                    // NSExceptions, and automatic stacktraces are replaced
                    // by the call-site symbols attached per event.
                    options.attachStacktrace = false
                    options.enableUncaughtNSExceptionReporting = false
                    options.beforeSend = { event in
                        RustrakReporter.passesThreshold(
                            eventLevelRawValue: event.level.rawValue,
                            thresholdRawValue: thresholdRawValue) ? event : nil
                    }
                }
            }
        }
    }

    func captureError(_ error: CapturedTelemetryError) {
        let exception = Exception(value: error.message, type: error.typeName)
        exception.stacktrace = Self.stacktrace(fromSymbols: error.stacktrace)
        let event = Event(level: .error)
        event.exceptions = [exception]
        let component = self.component
        scheduleCapture(event: event) { scope in
            scope.setTag(value: error.context, key: "context")
            scope.setTag(value: component, key: "component")
            scope.setLevel(.error)
        }
    }

    func captureMessage(level: TelemetryLogLevel, target: String, message: String) {
        let sentryLevel = Self.sentryLevel(level)
        let event = Event(level: sentryLevel)
        event.message = SentryMessage(formatted: message)
        let component = self.component
        scheduleCapture(event: event) { scope in
            scope.setTag(value: target, key: "target")
            scope.setTag(value: component, key: "component")
            scope.setLevel(sentryLevel)
        }
    }

    func flush(timeout: TimeInterval) {
        ensureStartScheduled()
        let deadline = Date().addingTimeInterval(timeout)
        while !enabledCheck() && Date() < deadline {
            Thread.sleep(forTimeInterval: 0.01)
        }
        guard enabledCheck() else { return }
        flushAction(max(0, deadline.timeIntervalSinceNow))
    }

    /// The `beforeSend` level predicate (rawValue compare, as the
    /// original direct Sentry init did), extracted for testability and
    /// used by the production closure above.
    static func passesThreshold(eventLevelRawValue: UInt, thresholdRawValue: UInt) -> Bool {
        eventLevelRawValue >= thresholdRawValue
    }

    /// Map a telemetry level to a Sentry level (Rust `sentry_level`):
    /// trace and debug both become debug.
    static func sentryLevel(_ level: TelemetryLogLevel) -> SentryLevel {
        switch level {
        case .trace, .debug: .debug
        case .info: .info
        case .warn: .warning
        case .error: .error
        }
    }

    /// Minimal DSN shape check: `scheme://publickey@host/project`.
    static func isValidDSN(_ dsn: String) -> Bool {
        guard let url = URL(string: dsn),
            let scheme = url.scheme, scheme == "http" || scheme == "https",
            url.user != nil,
            let host = url.host, !host.isEmpty,
            url.path.count > 1
        else {
            return false
        }
        return true
    }

    // MARK: - Stored stacktrace (Important: attach call-site symbols)

    /// Build a `SentryStacktrace` from `Thread.callStackSymbols` text
    /// captured at the original call site. Sentry's protocol order is
    /// oldest-first, so symbol lines (innermost-first) are reversed.
    static func stacktrace(fromSymbols symbols: String) -> SentryStacktrace? {
        let frames = symbols
            .split(separator: "\n", omittingEmptySubsequences: true)
            .reversed()
            .compactMap(frame(fromSymbolLine:))
        guard !frames.isEmpty else { return nil }
        return SentryStacktrace(frames: frames, registers: [:])
    }

    /// Parse one `callStackSymbols` line:
    /// `0   ModuleName   0x0000...   functionName + 42`.
    static func frame(fromSymbolLine line: Substring) -> Frame? {
        let parts = line.split(separator: " ", omittingEmptySubsequences: true)
        guard parts.count >= 3 else { return nil }
        let frame = Frame()
        frame.module = String(parts[1])
        frame.package = String(parts[1])
        frame.instructionAddress = String(parts[2])
        var functionParts = Array(parts.dropFirst(3))
        if functionParts.count >= 2, functionParts[functionParts.count - 2] == "+" {
            functionParts.removeLast(2)
        } else if let last = functionParts.last, last.hasPrefix("+") {
            functionParts.removeLast()
        }
        frame.function = functionParts.joined(separator: " ")
        return frame
    }

    // MARK: - Ordered start + capture dispatch

    private func scheduleCapture(event: Event, block: @escaping (Scope) -> Void) {
        ensureStartScheduled()
        let captureAction = self.captureAction
        dispatchWhenEnabled(attemptsLeft: 500) {
            captureAction(event, block)
        }
    }

    private func dispatchWhenEnabled(attemptsLeft: Int, _ action: @escaping () -> Void) {
        workQueue.async { [weak self] in
            guard let self else { return }
            if self.enabledCheck() {
                action()
            } else if attemptsLeft <= 0 {
                // Never execute the capture against a hub that is not
                // installed: drop it and say so once.
                self.warnDroppedCaptureOnce()
            } else {
                self.dispatchWhenEnabled(attemptsLeft: attemptsLeft - 1, action)
            }
        }
    }

    private func warnDroppedCaptureOnce() {
        lock.lock()
        if warnedAboutMismatch {
            lock.unlock()
            return
        }
        warnedAboutMismatch = true
        lock.unlock()
        ClientLogStore.shared.append(
            source: .launcher,
            level: .warn,
            target: "telemetry",
            message: "telemetry: rustrak capture dropped; SDK start did not complete")
    }

    private func ensureStartScheduled() {
        switch state.claim(dsn: dsn, thresholdRaw: threshold.rawValue) {
        case .claimed:
            let starter = self.starter
            let state = self.state
            workQueue.async {
                starter()
                state.markCompleted()
            }
        case .alreadyMine:
            break
        case .conflict:
            warnAboutMismatchOnce()
        }
    }

    /// A second reporter with a different DSN/threshold must not
    /// silently misroute: the first start wins (SentrySDK.start is
    /// process-global; restarting would replace the hub under in-flight
    /// events), and this reporter logs a warning saying so. Its captures
    /// still dispatch — to the first configuration.
    private func warnAboutMismatchOnce() {
        lock.lock()
        if warnedAboutMismatch {
            lock.unlock()
            return
        }
        warnedAboutMismatch = true
        lock.unlock()
        ClientLogStore.shared.append(
            source: .launcher,
            level: .warn,
            target: "telemetry",
            message: "telemetry: rustrak reporter DSN/threshold differs from the "
                + "already-started Sentry SDK; keeping the first configuration")
    }
}
