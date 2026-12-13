import XCTest

@testable import StardustMac

/// Mirrors the Rust `crates/telemetry` selector and config semantics.
final class TelemetrySelectorTests: XCTestCase {
    // MARK: - Selector (the five auto cases from Rust, plus explicit modes)

    func testAutoBothAlivePrefersHyperDX() {
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .auto, current: .off, hyperdxAlive: true, rustrakAlive: true),
            .hyperdx)
    }

    func testAutoOnlyRustrakAliveUsesRustrak() {
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .auto, current: .off, hyperdxAlive: false, rustrakAlive: true),
            .rustrak)
    }

    func testAutoBothDeadIsOff() {
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .auto, current: .rustrak, hyperdxAlive: false, rustrakAlive: false),
            .off)
    }

    func testAutoHyperDXReturnedSwitchesFromRustrak() {
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .auto, current: .rustrak, hyperdxAlive: true, rustrakAlive: true),
            .hyperdx)
    }

    func testAutoIgnoresCurrentWhenHyperDXDies() {
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .auto, current: .hyperdx, hyperdxAlive: false, rustrakAlive: true),
            .rustrak)
    }

    func testExplicitHyperDXModeIgnoresProbes() {
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .hyperdx, current: .off, hyperdxAlive: false, rustrakAlive: false),
            .hyperdx)
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .hyperdx, current: .rustrak, hyperdxAlive: true, rustrakAlive: true),
            .hyperdx)
    }

    func testExplicitRustrakModeIgnoresProbes() {
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .rustrak, current: .hyperdx, hyperdxAlive: true, rustrakAlive: false),
            .rustrak)
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .rustrak, current: .off, hyperdxAlive: false, rustrakAlive: true),
            .rustrak)
    }

    func testOffModeIsOff() {
        XCTAssertEqual(
            TelemetrySelector.nextBackend(mode: .off, current: .hyperdx, hyperdxAlive: true, rustrakAlive: true),
            .off)
    }

    // MARK: - Config parsing

    func testParseBackendNamesCaseAndSpaceTolerant() {
        XCTAssertEqual(TelemetryBackend.parse("auto"), .auto)
        XCTAssertEqual(TelemetryBackend.parse("HyperDx"), .hyperdx)
        XCTAssertEqual(TelemetryBackend.parse(" RUSTRAK "), .rustrak)
        XCTAssertEqual(TelemetryBackend.parse("off"), .off)
        XCTAssertNil(TelemetryBackend.parse(""))
        XCTAssertNil(TelemetryBackend.parse("bogus"))
        XCTAssertEqual(TelemetryBackend.hyperdx.asString, "hyperdx")
        XCTAssertEqual(TelemetryBackend.auto.asString, "auto")
    }

    func testParseLogLevelNames() {
        XCTAssertEqual(TelemetryLogLevel.parse("trace"), .trace)
        XCTAssertEqual(TelemetryLogLevel.parse("debug"), .debug)
        XCTAssertEqual(TelemetryLogLevel.parse("info"), .info)
        XCTAssertEqual(TelemetryLogLevel.parse("warn"), .warn)
        XCTAssertEqual(TelemetryLogLevel.parse("warning"), .warn)
        XCTAssertEqual(TelemetryLogLevel.parse("ERROR"), .error)
        XCTAssertNil(TelemetryLogLevel.parse("verbose"))
        XCTAssertNil(TelemetryLogLevel.parse(""))
        XCTAssertEqual(TelemetryLogLevel.warn.asString, "warn")
    }

    func testDefaultConfigValues() {
        let config = TelemetryConfig()
        XCTAssertEqual(config.backend, .auto)
        XCTAssertNil(config.hyperdxEndpoint)
        XCTAssertNil(config.hyperdxApiKey)
        XCTAssertNil(config.rustrakDsn)
        XCTAssertEqual(config.healthcheckTimeout, 2.0)
        XCTAssertEqual(config.recheckInterval, 300.0)
        #if DEBUG
            XCTAssertEqual(config.logThreshold, .debug)
        #else
            XCTAssertEqual(config.logThreshold, .warn)
        #endif
    }

    func testFromSourcesInvalidRuntimeFallsBackToValidCompiled() {
        let config = TelemetryConfig.fromSources(
            runtime: source(["STARDUST_TELEMETRY_BACKEND": "bogus"]),
            compiled: source(["STARDUST_TELEMETRY_BACKEND": "rustrak"]))
        XCTAssertEqual(config.backend, .rustrak)
    }

    func testFromSourcesValidRuntimeWinsOverCompiled() {
        let config = TelemetryConfig.fromSources(
            runtime: source(["STARDUST_TELEMETRY_BACKEND": "off"]),
            compiled: source(["STARDUST_TELEMETRY_BACKEND": "hyperdx"]))
        XCTAssertEqual(config.backend, .off)
    }

    func testFromSourcesNumbersAndLevelFallbacks() {
        let config = TelemetryConfig.fromSources(
            runtime: source([
                "STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS": "abc",
                "STARDUST_TELEMETRY_RECHECK_INTERVAL_S": "-5",
                "STARDUST_TELEMETRY_LEVEL": "bogus",
            ]),
            compiled: source([
                "STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS": "1500",
                "STARDUST_TELEMETRY_RECHECK_INTERVAL_S": "60",
                "STARDUST_TELEMETRY_LEVEL": "info",
            ]))
        XCTAssertEqual(config.healthcheckTimeout, 1.5)
        XCTAssertEqual(config.recheckInterval, 60)
        XCTAssertEqual(config.logThreshold, .info)
    }

    func testFromSourcesDSNRuntimeAliasBeatsCompiledPrimary() {
        let config = TelemetryConfig.fromSources(
            runtime: source(["STARDUST_SENTRY_DSN": "rt-alias"]),
            compiled: source([
                "STARDUST_RUSTRAK_DSN": "ct-primary",
                "STARDUST_SENTRY_DSN": "ct-alias",
            ]))
        XCTAssertEqual(config.rustrakDsn, "rt-alias")

        let primary = TelemetryConfig.fromSources(
            runtime: source([
                "STARDUST_RUSTRAK_DSN": "rt-primary",
                "STARDUST_SENTRY_DSN": "rt-alias",
            ]),
            compiled: source(["STARDUST_RUSTRAK_DSN": "ct-primary"]))
        XCTAssertEqual(primary.rustrakDsn, "rt-primary")
    }

    func testFromSourcesBlankRuntimeFallsBackToCompiledStrings() {
        let config = TelemetryConfig.fromSources(
            runtime: source([
                "STARDUST_HYPERDX_ENDPOINT": "  ",
                "STARDUST_HYPERDX_API_KEY": "runtime-key",
            ]),
            compiled: source([
                "STARDUST_HYPERDX_ENDPOINT": "https://compiled.example",
                "STARDUST_HYPERDX_API_KEY": "compiled-key",
            ]))
        XCTAssertEqual(config.hyperdxEndpoint, "https://compiled.example")
        XCTAssertEqual(config.hyperdxApiKey, "runtime-key")
    }

    func testFromSourcesAllInvalidGivesDefaults() {
        let config = TelemetryConfig.fromSources(
            runtime: source([
                "STARDUST_TELEMETRY_BACKEND": "bogus",
                "STARDUST_TELEMETRY_LEVEL": "bogus",
                "STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS": "abc",
                "STARDUST_TELEMETRY_RECHECK_INTERVAL_S": "xyz",
            ]),
            compiled: source([:]))
        XCTAssertEqual(config.backend, .auto)
        XCTAssertEqual(config.healthcheckTimeout, 2.0)
        XCTAssertEqual(config.recheckInterval, 300.0)
    }

    func testHyperDXEndpointNormalization() {
        XCTAssertEqual(
            HyperDxReporter.normalizeEndpoint("http://127.0.0.1:4318"),
            "http://127.0.0.1:4318/v1/logs")
        XCTAssertEqual(
            HyperDxReporter.normalizeEndpoint("http://127.0.0.1:4318/v1/logs/v1/logs/"),
            "http://127.0.0.1:4318/v1/logs")
        XCTAssertEqual(
            HyperDxReporter.normalizeEndpoint("http://127.0.0.1:4318?token=abc"),
            "http://127.0.0.1:4318?token=abc")
    }

    private func source(_ pairs: [String: String]) -> (String) -> String? {
        { pairs[$0] }
    }
}
