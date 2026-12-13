import OpenTelemetryApi
import OpenTelemetrySdk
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

    // MARK: - Description redaction

    func testDescriptionRedactsSecrets() {
        let config = TelemetryConfig(
            hyperdxEndpoint: "https://sentinel-endpoint.example/ingest",
            hyperdxApiKey: "sentinel-hyperdx-key-12345",
            rustrakDsn: "https://sentinel-dsn-key@sentinel-host.example/42")
        let shown = config.description
        XCTAssertFalse(shown.contains("sentinel-endpoint"), shown)
        XCTAssertFalse(shown.contains("sentinel-hyperdx-key-12345"), shown)
        XCTAssertFalse(shown.contains("sentinel-dsn-key"), shown)
        XCTAssertTrue(shown.contains("hyperdx_api_key: <set>"), shown)
        XCTAssertTrue(shown.contains("rustrak_dsn: <set>"), shown)
        XCTAssertTrue(shown.contains("hyperdx_endpoint: <set>"), shown)
    }

    // MARK: - DSN resolution edges

    func testFromSourcesDSNCompiledPrimaryAlone() {
        let config = TelemetryConfig.fromSources(
            runtime: source([:]),
            compiled: source(["STARDUST_RUSTRAK_DSN": "ct-primary"]))
        XCTAssertEqual(config.rustrakDsn, "ct-primary")
    }

    func testFromSourcesDSNCompiledAliasAlone() {
        let config = TelemetryConfig.fromSources(
            runtime: source([:]),
            compiled: source(["STARDUST_SENTRY_DSN": "ct-alias"]))
        XCTAssertEqual(config.rustrakDsn, "ct-alias")
    }

    func testFromSourcesDSNBlankRuntimePrimaryFallsBackToRuntimeAlias() {
        let config = TelemetryConfig.fromSources(
            runtime: source([
                "STARDUST_RUSTRAK_DSN": "  ",
                "STARDUST_SENTRY_DSN": "rt-alias",
            ]),
            compiled: source(["STARDUST_RUSTRAK_DSN": "ct-primary"]))
        XCTAssertEqual(config.rustrakDsn, "rt-alias")
    }

    // MARK: - Duration edges

    func testDurationEdges() {
        let zero = TelemetryConfig.fromSources(
            runtime: source([
                "STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS": "0",
                "STARDUST_TELEMETRY_RECHECK_INTERVAL_S": "0",
            ]),
            compiled: source([:]))
        XCTAssertEqual(zero.healthcheckTimeout, 0)
        XCTAssertEqual(zero.recheckInterval, 1, "recheck 0 clamps to the 1s floor")

        let fractional = TelemetryConfig.fromSources(
            runtime: source(["STARDUST_TELEMETRY_RECHECK_INTERVAL_S": "1.5"]),
            compiled: source([:]))
        XCTAssertEqual(fractional.recheckInterval, 300, "fractional recheck is invalid -> default")

        let spaced = TelemetryConfig.fromSources(
            runtime: source(["STARDUST_TELEMETRY_RECHECK_INTERVAL_S": " 2 "]),
            compiled: source([:]))
        XCTAssertEqual(spaced.recheckInterval, 2)
    }

    func testClampedRecheckIntervalBounds() {
        XCTAssertEqual(TelemetryConfig.clampedRecheckInterval(0), 1)
        XCTAssertEqual(TelemetryConfig.clampedRecheckInterval(0.5), 1)
        XCTAssertEqual(TelemetryConfig.clampedRecheckInterval(60), 60)
        XCTAssertEqual(TelemetryConfig.clampedRecheckInterval(1e18), 86_400)
        let huge = TelemetryConfig.fromSources(
            runtime: source(["STARDUST_TELEMETRY_RECHECK_INTERVAL_S": "999999999999"]),
            compiled: source([:]))
        XCTAssertEqual(huge.recheckInterval, 86_400)
    }

    // MARK: - Level mappings

    func testSeverityMappingMatchesOTLPScale() {
        XCTAssertEqual(HyperDxReporter.severity(.trace).rawValue, 1)
        XCTAssertEqual(HyperDxReporter.severity(.debug).rawValue, 5)
        XCTAssertEqual(HyperDxReporter.severity(.info).rawValue, 9)
        XCTAssertEqual(HyperDxReporter.severity(.warn).rawValue, 13)
        XCTAssertEqual(HyperDxReporter.severity(.error).rawValue, 17)
    }

    func testSentryLevelMapping() {
        XCTAssertEqual(String(describing: RustrakReporter.sentryLevel(.trace)), "debug")
        XCTAssertEqual(String(describing: RustrakReporter.sentryLevel(.debug)), "debug")
        XCTAssertEqual(String(describing: RustrakReporter.sentryLevel(.info)), "info")
        XCTAssertEqual(String(describing: RustrakReporter.sentryLevel(.warn)), "warning")
        XCTAssertEqual(String(describing: RustrakReporter.sentryLevel(.error)), "error")
    }

    func testIsValidDSN() {
        XCTAssertTrue(RustrakReporter.isValidDSN("http://publickey@127.0.0.1:9000/1"))
        XCTAssertTrue(RustrakReporter.isValidDSN("https://key@example.com/42"))
        XCTAssertFalse(RustrakReporter.isValidDSN("not a dsn"))
        XCTAssertFalse(RustrakReporter.isValidDSN("http://host.example/1"))
        XCTAssertFalse(RustrakReporter.isValidDSN("ftp://key@host.example/1"))
        XCTAssertFalse(RustrakReporter.isValidDSN("http://key@host.example/"))
        XCTAssertFalse(RustrakReporter.isValidDSN("http://key@host.example"))
        XCTAssertFalse(RustrakReporter.isValidDSN(""))
    }

    func testNormalizeEndpointRepeatedSuffixesAndQuery() {
        XCTAssertEqual(
            HyperDxReporter.normalizeEndpoint("http://127.0.0.1:4318/v1/logs/v1/logs/v1/logs"),
            "http://127.0.0.1:4318/v1/logs")
        XCTAssertEqual(
            HyperDxReporter.normalizeEndpoint("http://127.0.0.1:4318/v1/logs?token=abc"),
            "http://127.0.0.1:4318/v1/logs?token=abc")
        XCTAssertEqual(
            HyperDxReporter.normalizeEndpoint("  http://127.0.0.1:4318/  "),
            "http://127.0.0.1:4318/v1/logs")
    }

    // MARK: - OTLP JSON exporter serialization

    func testJsonExporterSerializesOTLPLogsJSON() throws {
        let record = makeLogRecord()
        let data = JsonOtlpLogExporter.serialize(logRecords: [record])
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let resourceLogs = try XCTUnwrap(json["resourceLogs"] as? [[String: Any]])
        XCTAssertEqual(resourceLogs.count, 1)
        let scopeLogs = try XCTUnwrap(resourceLogs[0]["scopeLogs"] as? [[String: Any]])
        let records = try XCTUnwrap(scopeLogs[0]["logRecords"] as? [[String: Any]])
        XCTAssertEqual(records.count, 1)
        XCTAssertEqual(records[0]["severityNumber"] as? Int, 17)
        XCTAssertEqual(records[0]["severityText"] as? String, "ERROR")
        XCTAssertEqual(
            (records[0]["body"] as? [String: Any])?["stringValue"] as? String, "boom")
        let attributes = try XCTUnwrap(records[0]["attributes"] as? [[String: Any]])
        let byKey = Dictionary(
            uniqueKeysWithValues: attributes.compactMap { entry -> (String, Any)? in
                guard let key = entry["key"] as? String, let value = entry["value"] else { return nil }
                return (key, value)
            })
        XCTAssertEqual((byKey["exception.type"] as? [String: Any])?["stringValue"] as? String, "BoomError")
        XCTAssertNotNil(records[0]["timeUnixNano"])
    }

    private func makeLogRecord() -> ReadableLogRecord {
        ReadableLogRecord(
            resource: Resource(attributes: ["service.name": .string("swiftui")]),
            instrumentationScopeInfo: InstrumentationScopeInfo(name: "swiftui"),
            timestamp: Date(timeIntervalSince1970: 1_700_000_000),
            severity: .error,
            body: .string("boom"),
            attributes: ["exception.type": .string("BoomError")])
    }

    private func source(_ pairs: [String: String]) -> (String) -> String? {
        { pairs[$0] }
    }
}
