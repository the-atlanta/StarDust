import Foundation
import StardustClient

/// C-function entry point for the chained uncaught-exception handler.
/// Kept as a free function so it can be installed as an
/// `NSUncaughtExceptionHandler`; all it does is enqueue.
private func telemetryUncaughtExceptionHandler(_ exception: NSException) {
    TelemetryManager.handleUncaughtException(exception)
}


/// A telemetry backend that can receive errors and log messages.
/// Mirror of the Rust `Reporter` trait.
protocol TelemetryReporter: Sendable {
    func captureError(_ error: CapturedTelemetryError)
    func captureMessage(level: TelemetryLogLevel, target: String, message: String)
    func flush(timeout: TimeInterval)
}

/// One captured error, with type/message/stacktrace taken at the call
/// site (Swift errors expose no `source()` chain to walk later).
struct CapturedTelemetryError: Sendable {
    let typeName: String
    let message: String
    let stacktrace: String
    let context: String
}

/// Telemetry configuration, normally built via ``TelemetryConfig/fromEnvironment(_:)``.
/// Mirror of Rust `TelemetryConfig` in `crates/telemetry/src/config.rs`.
struct TelemetryConfig: Sendable, Equatable {
    /// Default HyperDX healthcheck timeout when unset/invalid.
    /// 15s: cold TLS+first response via slow NAT routinely exceeds 2s.
    static let defaultHealthcheckTimeout: TimeInterval = 15.0
    /// Default interval between backend rechecks when unset/invalid.
    static let defaultRecheckInterval: TimeInterval = 300.0

    var backend: TelemetryBackend
    var hyperdxEndpoint: String?
    var hyperdxApiKey: String?
    var rustrakDsn: String?
    var healthcheckTimeout: TimeInterval
    var recheckInterval: TimeInterval
    var logThreshold: TelemetryLogLevel

    init(
        backend: TelemetryBackend = .auto,
        hyperdxEndpoint: String? = nil,
        hyperdxApiKey: String? = nil,
        rustrakDsn: String? = nil,
        healthcheckTimeout: TimeInterval = TelemetryConfig.defaultHealthcheckTimeout,
        recheckInterval: TimeInterval = TelemetryConfig.defaultRecheckInterval,
        logThreshold: TelemetryLogLevel = TelemetryConfig.defaultLogLevel()
    ) {
        self.backend = backend
        self.hyperdxEndpoint = hyperdxEndpoint
        self.hyperdxApiKey = hyperdxApiKey
        self.rustrakDsn = rustrakDsn
        self.healthcheckTimeout = healthcheckTimeout
        self.recheckInterval = recheckInterval
        self.logThreshold = logThreshold
    }

    /// Debug in DEBUG builds, `.warn` otherwise (Rust `default_log_level`).
    static func defaultLogLevel() -> TelemetryLogLevel {
        #if DEBUG
            .debug
        #else
            .warn
        #endif
    }

    /// Bounds for the effective recheck interval: floor 1s (0 would spin
    /// the probe loop), ceiling 86400s (also keeps the loop's
    /// nanosecond conversion from trapping on huge values).
    static let minRecheckInterval: TimeInterval = 1
    static let maxRecheckInterval: TimeInterval = 86_400

    static func clampedRecheckInterval(_ interval: TimeInterval) -> TimeInterval {
        min(maxRecheckInterval, max(minRecheckInterval, interval))
    }

    /// Build from environment variables. `STARDUST_SENTRY_DSN` aliases the DSN.
    ///
    /// The compiled tier reads the same env-named keys from
    /// `Bundle.main.infoDictionary`: packaging bakes OBT defaults into
    /// the app's Info.plist (the Swift analog of Rust's compile-time
    /// `option_env!` values), so a shipped build carries its telemetry
    /// configuration even with no process environment set.
    static func fromEnvironment(
        _ environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> TelemetryConfig {
        fromSources(
            runtime: { environment[$0] },
            compiled: { Bundle.main.infoDictionary?[$0] as? String })
    }

    /// Alias matching the Rust `from_env` name.
    static func fromEnv(
        _ environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> TelemetryConfig {
        fromEnvironment(environment)
    }

    /// Pure composition behind ``fromEnvironment(_:)``: runtime parse >
    /// compiled parse > default. Blank is absent; an invalid runtime value
    /// must not shadow a valid compiled one (Rust `from_sources`).
    static func fromSources(
        runtime: (String) -> String?,
        compiled: (String) -> String?
    ) -> TelemetryConfig {
        TelemetryConfig(
            backend: resolveParsed(
                runtime: runtime, compiled: compiled,
                name: "STARDUST_TELEMETRY_BACKEND",
                parse: TelemetryBackend.parse, default: .auto),
            hyperdxEndpoint: resolveString(runtime: runtime, compiled: compiled, name: "STARDUST_HYPERDX_ENDPOINT"),
            hyperdxApiKey: resolveString(runtime: runtime, compiled: compiled, name: "STARDUST_HYPERDX_API_KEY"),
            rustrakDsn: resolveDSN(
                runtimePrimary: runtime("STARDUST_RUSTRAK_DSN"),
                runtimeAlias: runtime("STARDUST_SENTRY_DSN"),
                compiledPrimary: compiled("STARDUST_RUSTRAK_DSN"),
                compiledAlias: compiled("STARDUST_SENTRY_DSN")),
            healthcheckTimeout: resolveParsed(
                runtime: runtime, compiled: compiled,
                name: "STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS",
                parse: parseDurationMs, default: defaultHealthcheckTimeout),
            recheckInterval: clampedRecheckInterval(resolveParsed(
                runtime: runtime, compiled: compiled,
                name: "STARDUST_TELEMETRY_RECHECK_INTERVAL_S",
                parse: parseDurationS, default: defaultRecheckInterval)),
            logThreshold: resolveParsed(
                runtime: runtime, compiled: compiled,
                name: "STARDUST_TELEMETRY_LEVEL",
                parse: TelemetryLogLevel.parse, default: defaultLogLevel()))
    }

    private static func nonEmptyTrimmed(_ value: String?) -> String? {
        guard let trimmed = value?.trimmingCharacters(in: .whitespaces), !trimmed.isEmpty else {
            return nil
        }
        return trimmed
    }

    private static func pick(runtime: String?, compiled: String?) -> String? {
        nonEmptyTrimmed(runtime) ?? nonEmptyTrimmed(compiled)
    }

    private static func resolveString(
        runtime: (String) -> String?,
        compiled: (String) -> String?,
        name: String
    ) -> String? {
        pick(runtime: runtime(name), compiled: compiled(name))
    }

    private static func resolveParsed<T>(
        runtime: (String) -> String?,
        compiled: (String) -> String?,
        name: String,
        parse: (String) -> T?,
        default value: T
    ) -> T {
        nonEmptyTrimmed(runtime(name)).flatMap(parse)
            ?? nonEmptyTrimmed(compiled(name)).flatMap(parse)
            ?? value
    }

    /// DSN precedence (controller ruling): runtime primary > runtime alias
    /// > compiled primary > compiled alias.
    private static func resolveDSN(
        runtimePrimary: String?,
        runtimeAlias: String?,
        compiledPrimary: String?,
        compiledAlias: String?
    ) -> String? {
        nonEmptyTrimmed(runtimePrimary)
            ?? nonEmptyTrimmed(runtimeAlias)
            ?? nonEmptyTrimmed(compiledPrimary)
            ?? nonEmptyTrimmed(compiledAlias)
    }

    private static func parseDurationMs(_ input: String) -> TimeInterval? {
        parseNonNegativeInt(input).map { TimeInterval($0) / 1000 }
    }

    private static func parseDurationS(_ input: String) -> TimeInterval? {
        parseNonNegativeInt(input).map { TimeInterval($0) }
    }

    private static func parseNonNegativeInt(_ input: String) -> Int? {
        guard let value = Int(input.trimmingCharacters(in: .whitespaces)), value >= 0 else {
            return nil
        }
        return value
    }
}

extension TelemetryConfig: CustomStringConvertible {
    /// Secret-safe rendering: presence only (keys/DSN are never shown).
    var description: String {
        let presence: (String?) -> String = { $0 == nil ? "<unset>" : "<set>" }
        return "TelemetryConfig(backend: \(backend.asString), "
            + "hyperdx_endpoint: \(presence(hyperdxEndpoint)), "
            + "hyperdx_api_key: \(presence(hyperdxApiKey)), "
            + "rustrak_dsn: \(presence(rustrakDsn)), "
            + "healthcheck_timeout: \(healthcheckTimeout), "
            + "recheck_interval: \(recheckInterval), "
            + "log_threshold: \(logThreshold.asString))"
    }
}

extension TelemetryManager {
    /// Map a `ClientLogStore` level to a telemetry level. `.unknown`
    /// (unparseable) maps to `.warn` so such lines are not silently
    /// dropped below the production warn threshold.
    static func telemetryLevel(for level: LauncherLogLevel) -> TelemetryLogLevel {
        switch level {
        case .error: .error
        case .warn: .warn
        case .info: .info
        case .debug: .debug
        case .trace: .trace
        case .unknown: .warn
        }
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

extension TelemetryManager {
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

}
