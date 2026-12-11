import XCTest
@testable import StardustClient

final class BackendTests: XCTestCase {
    func testSettingsMappingPreservesEveryField() {
        var dto = Stardust_Core_V1_Settings()
        dto.dynamicColor = false
        dto.legacyDesign = true
        dto.animations = false
        dto.downloadConcurrency = 7
        dto.preloadDisabledMods = true
        dto.jvmCollector = "zgc"
        dto.jvmPreset = "performance"
        dto.jvmCustomArgs = ["-Xss1m"]
        dto.updateChannel = "beta"
        XCTAssertEqual(
            GRPCLauncherBackend.mapSettings(dto),
            LauncherSettings(
                dynamicColor: false, legacyDesign: true, animations: false,
                downloadConcurrency: 7, preloadDisabledMods: true,
                jvmCollector: "zgc", jvmPreset: "performance", jvmCustomArgs: ["-Xss1m"],
                updateChannel: "beta"
            )
        )
    }

    func testMockPatchPreservesOmittedValues() async throws {
        let backend: any LauncherBackend = MockLauncherBackend()
        let result = try await backend.updateSettings(.init(animations: false))
        XCTAssertFalse(result.animations)
        XCTAssertTrue(result.dynamicColor)
        let stored = try await backend.settings()
        XCTAssertEqual(stored, result)
    }

    func testFixtureLoadsBothSourcesAndMillisecondTimestamps() async throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: url) }
        try Data("""
        {"timestamp":1500,"source":"game","level":"info","target":"render","message":"готово"}
        {"timestamp":2000,"source":"launcher","level":"debug","target":"sync","message":"done"}
        """.utf8).write(to: url)
        let entries = try await MockLauncherBackend(logFixture: url).logs()
        XCTAssertEqual(entries.map(\.source), [.game, .launcher])
        XCTAssertEqual(entries.first?.timestamp.timeIntervalSince1970, 1.5)
        XCTAssertEqual(entries.first?.message, "готово")
    }

    func testMockInstallEnablesLaunchThenStopKeepsInstallation() async throws {
        let backend: any LauncherBackend = MockLauncherBackend()
        let initial = try await backend.build()
        XCTAssertFalse(initial.installed)
        let installed = try await backend.install()
        XCTAssertTrue(installed.installed)
        let running = try await backend.launch()
        XCTAssertTrue(running.running)
        let stopped = try await backend.stop()
        XCTAssertTrue(stopped.installed)
        XCTAssertFalse(stopped.running)
    }

    func testLiveDoesNotSilentlyServeMock() async throws {
        let backend = GRPCLauncherBackend(port: 0, timeout: .milliseconds(500))
        do {
            _ = try await backend.logs()
            XCTFail("An unreachable core cannot silently serve logs")
        } catch LauncherBackendError.unavailable {
        }
    }

    func testLogMappingPreservesFieldsAndSources() {
        var dto = Stardust_Core_V1_LogEntry()
        dto.timestampMs = 1500
        dto.source = .installer
        dto.level = .warn
        dto.target = "installer::fabric"
        dto.message = "done"
        dto.seq = 7
        let entry = GRPCLauncherBackend.mapLogEntry(dto)
        XCTAssertEqual(entry.timestamp.timeIntervalSince1970, 1.5)
        XCTAssertEqual(entry.source, .core) // installer lines are core-side
        XCTAssertEqual(entry.level, .warn)
        XCTAssertEqual(entry.target, "installer::fabric")
        XCTAssertEqual(entry.message, "done")

        dto.source = .core
        dto.level = .error
        XCTAssertEqual(GRPCLauncherBackend.mapLogEntry(dto).source, .core)
        XCTAssertEqual(GRPCLauncherBackend.mapLogEntry(dto).level, .error)
    }

    func testLiveVersionFailsWithoutCore() async throws {
        let backend = GRPCLauncherBackend(port: 0, timeout: .milliseconds(500))
        do {
            _ = try await backend.version()
            XCTFail("An unreachable core cannot supply a version")
        } catch LauncherBackendError.unavailable {
        }
    }

    func testLiveRoundTripWhenCoreIsProvided() async throws {
        guard let value = ProcessInfo.processInfo.environment["STARDUST_SMOKE_CORE_PORT"], let port = UInt16(value) else {
            throw XCTSkip("Set STARDUST_SMOKE_CORE_PORT for an isolated Rust core")
        }
        let backend = GRPCLauncherBackend(port: port)
        let version = try await backend.version()
        XCTAssertFalse(version.core.isEmpty)
        XCTAssertEqual(version.protocolVersion, "1")
        let ready = try await backend.health()
        XCTAssertTrue(ready)
        let updated = try await backend.updateSettings(.init(animations: false))
        XCTAssertFalse(updated.animations)
        XCTAssertTrue(updated.dynamicColor)
        let stored = try await backend.settings()
        XCTAssertEqual(stored, updated)
    }
}
