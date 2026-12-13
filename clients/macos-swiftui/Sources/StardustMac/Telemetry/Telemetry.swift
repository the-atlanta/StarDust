import Foundation
import StardustClient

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
    static let defaultHealthcheckTimeout: TimeInterval = 2.0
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

    /// Build from environment variables. `STARDUST_SENTRY_DSN` aliases the DSN.
    static func fromEnvironment(
        _ environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> TelemetryConfig {
        fromSources(runtime: { environment[$0] }, compiled: { _ in nil })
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
            recheckInterval: resolveParsed(
                runtime: runtime, compiled: compiled,
                name: "STARDUST_TELEMETRY_RECHECK_INTERVAL_S",
                parse: parseDurationS, default: defaultRecheckInterval),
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
            + "hyperdx_endpoint: \(hyperdxEndpoint ?? "<unset>"), "
            + "hyperdx_api_key: \(presence(hyperdxApiKey)), "
            + "rustrak_dsn: \(presence(rustrakDsn)), "
            + "healthcheck_timeout: \(healthcheckTimeout), "
            + "recheck_interval: \(recheckInterval), "
            + "log_threshold: \(logThreshold.asString))"
    }
}
