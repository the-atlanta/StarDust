import Foundation
import Sentry

/// Reporter posting Sentry-protocol events to a Rustrak DSN via
/// sentry-cocoa. There is exactly one process-global `SentrySDK.start`
/// (guarded, started lazily on first use so modes that never route to
/// Rustrak never install Sentry's global handlers). Mirror of Rust
/// `rustrak.rs`, adapted to sentry-cocoa's global-start model.
final class RustrakReporter: TelemetryReporter, @unchecked Sendable {
    private final class StartedBox: @unchecked Sendable {
        var started = false
    }

    private static let startedBox = StartedBox()
    private static let startLock = NSLock()

    private let dsn: String
    private let component: String
    private let threshold: SentryLevel
    private let lock = NSLock()
    private var started = false

    /// Build a reporter bound to `dsn`; `nil` when the DSN is malformed
    /// (Rust rejects unparseable DSNs the same way).
    init?(dsn: String, component: String, threshold: TelemetryLogLevel) {
        guard Self.isValidDSN(dsn) else { return nil }
        self.dsn = dsn
        self.component = component
        self.threshold = Self.sentryLevel(threshold)
    }

    func captureError(_ error: CapturedTelemetryError) {
        ensureStarted()
        let exception = Exception(value: error.message, type: error.typeName)
        let event = Event(level: .error)
        event.exceptions = [exception]
        let component = self.component
        SentrySDK.capture(event: event) { scope in
            scope.setTag(value: error.context, key: "context")
            scope.setTag(value: component, key: "component")
            scope.setLevel(.error)
        }
    }

    func captureMessage(level: TelemetryLogLevel, target: String, message: String) {
        ensureStarted()
        let sentryLevel = Self.sentryLevel(level)
        let event = Event(level: sentryLevel)
        event.message = SentryMessage(formatted: message)
        let component = self.component
        SentrySDK.capture(event: event) { scope in
            scope.setTag(value: target, key: "target")
            scope.setTag(value: component, key: "component")
            scope.setLevel(sentryLevel)
        }
    }

    func flush(timeout: TimeInterval) {
        guard isStarted() else { return }
        SentrySDK.flush(timeout: timeout)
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

    private func isStarted() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return started
    }

    private func ensureStarted() {
        lock.lock()
        if started {
            lock.unlock()
            return
        }
        started = true
        lock.unlock()

        Self.startLock.lock()
        defer { Self.startLock.unlock() }
        guard !Self.startedBox.started else { return }
        Self.startedBox.started = true

        let dsn = self.dsn
        let component = self.component
        let thresholdRawValue = self.threshold.rawValue
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.0.0"
        let environment = self.threshold == .debug ? "obt" : "production"
        SentrySDK.start { options in
            options.dsn = dsn
            options.releaseName = "\(component)@\(version)"
            options.environment = environment
            options.sendDefaultPii = false
            options.tracesSampleRate = 0
            options.beforeSend = { event in
                event.level.rawValue >= thresholdRawValue ? event : nil
            }
        }
    }
}
