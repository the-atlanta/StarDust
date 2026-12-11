import StardustClient
import XCTest

@testable import StardustMac

/// Tests for the launch state machine and the observable app state.
@MainActor
final class AppStateTests: XCTestCase {
    func testInstallThenPlayThenStopFollowsTheStateMachine() async throws {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        await app.connect()
        XCTAssertEqual(app.launchBuild?.installed, false)
        XCTAssertEqual(app.launchState, .idle)

        await app.install()?.value
        XCTAssertEqual(app.launchBuild?.installed, true)
        XCTAssertEqual(app.launchState, .idle)

        await app.play()?.value
        XCTAssertEqual(app.launchState, .running)
        XCTAssertEqual(app.launchBuild?.running, true)

        app.stop()
        await app.waitForLaunchOperation()
        XCTAssertEqual(app.launchState, .idle)
        XCTAssertEqual(app.launchBuild?.running, false)
    }

    func testProgressSheetClosesOnSuccessAndStaysOnFailure() async throws {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        await app.connect()
        app.activeSheet = .progress
        await app.install()?.value
        XCTAssertNil(app.activeSheet)

        let failing = AppState(backend: FailingBackend(), isMock: true)
        await failing.connect()
        failing.activeSheet = .progress
        await failing.play()?.value
        XCTAssertEqual(failing.activeSheet, .progress)
    }

    func testCancellingInstallReturnsToIdle() async throws {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .milliseconds(200)), isMock: true)
        await app.connect()

        let task = app.install()
        XCTAssertEqual(app.launchState, .downloading)
        app.stop()
        await task?.value
        XCTAssertEqual(app.launchState, .idle)
        XCTAssertEqual(app.launchBuild?.installed, false)
    }

    func testFailedLaunchKeepsTheReason() async throws {
        let app = AppState(backend: FailingBackend(), isMock: true)
        await app.connect()
        await app.play()?.value

        guard case .failed(let reason) = app.launchState else {
            return XCTFail("Expected a failed state, got \(app.launchState)")
        }
        XCTAssertFalse(reason.isEmpty)
    }

    func testFinishedInstallLandsInNotifications() async throws {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        await app.connect()
        await app.install()?.value

        XCTAssertEqual(app.notifications.first?.text, "Build installed")
        XCTAssertGreaterThan(app.unreadNotificationCount, 0)
    }

    func testBannedAccountCannotPlay() async throws {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        await app.connect()
        await app.install()?.value
        app.account.banReason = "Test ban"

        XCTAssertNil(app.play())
        XCTAssertNotNil(app.toastMessage)
    }

    func testConnectFailureIsRetryable() async throws {
        let app = AppState(backend: GRPCLauncherBackend(port: 0, timeout: .milliseconds(200)), isMock: false)
        await app.connect()
        XCTAssertNotNil(app.coreError)
        XCTAssertNil(app.coreVersion)
    }

    func testDeepLinksSelectRoutes() async throws {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        app.handle(URL(string: "stardust://logs")!)
        XCTAssertEqual(app.route, .logs)
        app.handle(URL(string: "https://example.com")!)
        XCTAssertEqual(app.route, .logs)
    }
}

/// A backend whose launch always fails, used to exercise the error path.
private struct FailingBackend: LauncherBackend {
    func version() async throws -> CoreVersion { .init(core: "test", protocolVersion: "1") }
    func health() async throws -> Bool { true }
    func settings() async throws -> LauncherSettings { .init() }
    func updateSettings(_ patch: LauncherSettingsPatch) async throws -> LauncherSettings { .init() }
    func logs() async throws -> [LauncherLogEntry] { [] }
    func build() async throws -> LauncherBuild {
        .init(name: "Stardust", version: "0", minecraft: "1.21.1", loader: "test", installed: true)
    }
    func launch() async throws -> LauncherBuild { throw LauncherBackendError.unavailable }
}

// MARK: - Custom profile, test-server access, JVM arguments

@MainActor
extension AppStateTests {
    func testCustomProfileUnlocksEveryMod() {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        app.select(profile: .performance)
        XCTAssertTrue(app.mods.contains { $0.isLocked }, "setup: other-profile mods lock")

        app.select(profile: .custom)
        XCTAssertEqual(app.selectedProfile, .custom)
        XCTAssertFalse(app.mods.contains { $0.isLocked }, "Custom unlocks every mod")
    }

    func testQualitySelectionStillLocksPerformanceMods() {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        app.select(profile: .quality)
        XCTAssertTrue(app.mods.contains { $0.profile == .performance && $0.isLocked })
        app.select(profile: .custom)
        XCTAssertFalse(app.mods.contains { $0.isLocked })
    }

    func testMockAdminSeesAndSelectsTestServer() {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        XCTAssertTrue(app.hasTestServerAccess, "demo account is an administrator")
        app.select(serverKind: .test)
        XCTAssertEqual(app.selectedServerKind, .test)
        XCTAssertEqual(app.activeServer.players, app.testServer.players)
    }

    func testMockNonAdminHasNoTestServerAccess() {
        let app = AppState(
            backend: MockLauncherBackend(operationDelay: .zero), isMock: true, mockNoAdmin: true)
        XCTAssertFalse(app.account.isAdmin)
        XCTAssertFalse(app.hasTestServerAccess)
        app.select(serverKind: .test)
        XCTAssertEqual(app.selectedServerKind, .public, "selection is refused without access")
        XCTAssertEqual(app.activeServer.players, app.server.players)
    }

    func testLiveModeNeverFabricatesTestServerAccess() {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: false)
        XCTAssertFalse(app.hasTestServerAccess, "no core account API yet: access stays hidden")
        app.select(serverKind: .test)
        XCTAssertEqual(app.selectedServerKind, .public)
    }

    func testEnvironmentParsesMockNoAdmin() {
        let byArg = AppEnvironment(arguments: ["Stardust", "--mock", "--mock-no-admin"], environment: [:])
        XCTAssertTrue(byArg.mockNoAdmin)
        let byEnv = AppEnvironment(arguments: ["Stardust"], environment: ["STARDUST_MOCK_NO_ADMIN": "1"])
        XCTAssertTrue(byEnv.mockNoAdmin)
        let plain = AppEnvironment(arguments: ["Stardust"], environment: [:])
        XCTAssertFalse(plain.mockNoAdmin)
    }
}

// MARK: - Server endpoint states (403 / silent / partial payload)

@MainActor
extension AppStateTests {
    func testEndpointClassification() {
        XCTAssertEqual(ServerEndpointState.classify(httpStatusCode: 200), .available)
        XCTAssertEqual(ServerEndpointState.classify(httpStatusCode: 204), .available)
        XCTAssertEqual(ServerEndpointState.classify(httpStatusCode: 403), .forbidden)
        XCTAssertEqual(ServerEndpointState.classify(httpStatusCode: 500), .unreachable)
        XCTAssertEqual(ServerEndpointState.classify(httpStatusCode: 401), .unreachable)
        XCTAssertEqual(
            ServerEndpointState.classify(error: URLError(.timedOut)), .unreachable)
    }

    func testPartialPayloadDecodesPresentFieldsOnly() throws {
        let json = #"{"players":["Nikki","Kai"],"pingMs":12}"#
        let status = try JSONDecoder().decode(ServerStatus.self, from: Data(json.utf8))
        XCTAssertEqual(status.players, ["Nikki", "Kai"])
        XCTAssertEqual(status.pingMs, 12)
        XCTAssertNil(status.maxPlayers)
        XCTAssertNil(status.tps)
        XCTAssertNil(status.mspt)
        XCTAssertNil(status.rssMB)
        XCTAssertNil(status.uptime)
        XCTAssertTrue(status.hasAnyMetrics)
        XCTAssertEqual(status.summaryLine, "online · 2 players · 12 ms")
    }

    func testEmptyPayloadDecodesToNoMetrics() throws {
        let status = try JSONDecoder().decode(ServerStatus.self, from: Data("{}".utf8))
        XCTAssertFalse(status.hasAnyMetrics)
        XCTAssertNil(status.players)
        XCTAssertNil(status.summaryLine)
        XCTAssertEqual(status.playerList, [])
    }

    func testPlayerObjectsDecodeToNames() throws {
        let json = #"{"players":[{"name":"Nikki"},{"name":"Kai"}],"maxPlayers":20,"rss":512.5}"#
        let status = try JSONDecoder().decode(ServerStatus.self, from: Data(json.utf8))
        XCTAssertEqual(status.players, ["Nikki", "Kai"])
        XCTAssertEqual(status.maxPlayers, 20)
        XCTAssertEqual(status.rssMB, 512.5)
    }

    func testForbiddenMockModeHasNoMetricsOrPingChip() {
        let app = AppState(
            backend: MockLauncherBackend(operationDelay: .zero), isMock: true,
            mockServerMode: .forbidden)
        XCTAssertEqual(app.serverEndpointState, .forbidden)
        XCTAssertFalse(app.activeServer.hasAnyMetrics)
        XCTAssertNil(app.serverPingText)
        XCTAssertNil(app.serverPlayersText)
        XCTAssertEqual(app.serverUnavailableText, "Server data unavailable")
    }

    func testSilentMockModeRecoversOnRetry() async {
        let app = AppState(
            backend: MockLauncherBackend(operationDelay: .zero), isMock: true,
            mockServerMode: .silent)
        XCTAssertEqual(app.serverEndpointState, .unreachable)
        XCTAssertEqual(app.serverUnavailableText, "No connection to the server")

        await app.refreshServerData()
        XCTAssertEqual(app.serverEndpointState, .unreachable, "first retry still silent")

        await app.refreshServerData()
        XCTAssertEqual(app.serverEndpointState, .available, "second retry recovers")
        XCTAssertEqual(app.server.players, SampleData.server.players)
        XCTAssertFalse(app.activeServer.hasAnyMetrics == false)
    }

    func testPartialMockModeSendsPlayersAndPingOnly() {
        let app = AppState(
            backend: MockLauncherBackend(operationDelay: .zero), isMock: true,
            mockServerMode: .partial)
        XCTAssertEqual(app.serverEndpointState, .available)
        XCTAssertEqual(app.server.players?.count, 8)
        XCTAssertEqual(app.server.pingMs, 42)
        XCTAssertNil(app.server.mspt)
        XCTAssertNil(app.server.rssMB)
        XCTAssertNil(app.server.tps)
        XCTAssertEqual(app.serverPlayersText, "8")
        XCTAssertEqual(app.serverPingText, "42 ms")
    }

    func testMockServerModeParsing() {
        let byArg = AppEnvironment(
            arguments: ["Stardust", "--mock-server=silent"], environment: [:])
        XCTAssertEqual(byArg.mockServerMode, .silent)
        let byEnv = AppEnvironment(
            arguments: ["Stardust"], environment: ["STARDUST_MOCK_SERVER": "forbidden"])
        XCTAssertEqual(byEnv.mockServerMode, .forbidden)
        let clamped = AppEnvironment(
            arguments: ["Stardust"], environment: ["STARDUST_MOCK_SERVER": "bogus"])
        XCTAssertEqual(clamped.mockServerMode, .available)
    }
}

// MARK: - Incompatible-mod warnings (warn, never refuse)

@MainActor
extension AppStateTests {
    private func enable(_ name: String, in app: AppState) {
        guard let mod = app.mods.first(where: { $0.name == name }) else {
            XCTFail("no mock mod named \(name)"); return
        }
        if !mod.isEnabled { app.toggle(modID: mod.id) }
    }

    func testMockConflictProducesWarningButLaunchProceeds() async throws {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        await app.connect()
        await app.install()?.value

        // Distant Horizons ships enabled; turn Voxy on to create the pair.
        XCTAssertTrue(app.launchWarnings.isEmpty, "no conflict yet")
        enable("Voxy", in: app)
        XCTAssertFalse(app.activeConflicts.isEmpty)
        XCTAssertEqual(app.launchWarnings.count, 1)
        XCTAssertTrue(app.launchWarnings[0].contains("Distant Horizons"))
        XCTAssertTrue(app.launchWarnings[0].contains("Voxy"))

        let task = app.play()
        XCTAssertNotNil(task, "warning must not refuse the launch")
        XCTAssertNotNil(app.toastMessage, "warning is surfaced at launch attempt")
        await task?.value
        XCTAssertEqual(app.launchState, .running)
    }

    func testSingleEnabledModProducesNoWarning() {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        enable("Distant Horizons", in: app)
        // Voxy is disabled by default in the mock choices.
        XCTAssertTrue(app.launchWarnings.isEmpty)
    }

    func testLiveWarningsComeFromCoreSnapshotVerbatim() {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: false)
        app.launchBuild = LauncherBuild(
            name: "Stardust", version: "1", minecraft: "1.21.1", loader: "NeoForge",
            installed: true, warnings: ["core says: mod X may crash"])
        XCTAssertEqual(app.launchWarnings, ["core says: mod X may crash"])
    }
}

// MARK: - Account window: rename + full-body skin render

@MainActor
extension AppStateTests {
    func testPlayerNameValidation() {
        XCTAssertTrue(AppState.isValidPlayerName("Nikki"))
        XCTAssertTrue(AppState.isValidPlayerName("Steve_42"))
        XCTAssertFalse(AppState.isValidPlayerName("Ni"))
        XCTAssertFalse(AppState.isValidPlayerName("SeventeenCharsLong"))
        XCTAssertFalse(AppState.isValidPlayerName("bad name"))
        XCTAssertFalse(AppState.isValidPlayerName("bad-name"))
    }

    func testAccountStoreLoadsTheProfileAndRanks() async {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        let store = AccountStore()
        await store.load(app)
        XCTAssertEqual(store.profile?.badges.count, 2)
        XCTAssertEqual(app.account.username, store.profile?.username)
        XCTAssertNil(store.error)
    }

    func testAccountChangeFailureKeepsTheReason() async {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: false)
        let store = AccountStore()
        let done = await store.perform(app, success: "ok") {
            throw LauncherBackendError.core("account.name_taken")
        }
        XCTAssertFalse(done)
        XCTAssertEqual(store.error, "This nickname is already taken.")
    }

    func testBodyImageRendersFullBodyWithCape() {
        let skin = SkinTextures.mockSkin(seed: 7)
        let body = SkinTextures.bodyImage(
            from: skin, capeColor: SkinTextures.mockCapeColor(seed: 7))
        XCTAssertEqual(body.size.width, 18)
        XCTAssertEqual(body.size.height, 34)
        // Cape color is deterministic per seed.
        XCTAssertEqual(
            SkinTextures.mockCapeColor(seed: 7),
            SkinTextures.mockCapeColor(seed: 7))
    }
}

// MARK: - Human-readable error mapping (no raw RPCError text in UI)

@MainActor
extension AppStateTests {
    func testHumanErrorUnavailable() {
        let text = AppState.humanErrorText(LauncherBackendError.unavailable)
        XCTAssertEqual(text, "The local Stardust core is unavailable.")
        XCTAssertFalse(text.contains("GRPCCore"))
    }

    func testHumanErrorCoreCodes() {
        XCTAssertEqual(
            AppState.humanErrorText(LauncherBackendError.core("unauthenticated: token expired")),
            "Sign-in is required.")
        XCTAssertEqual(
            AppState.humanErrorText(LauncherBackendError.core("download.not_found [launch.failed]")),
            "A required file could not be downloaded.")
        XCTAssertEqual(
            AppState.humanErrorText(LauncherBackendError.core("http.connect_failed [sync.failed]")),
            "Could not connect to the server.")
        XCTAssertEqual(
            AppState.humanErrorText(LauncherBackendError.core("launch.no_session")),
            "Sign-in is required.")
    }

    func testHumanErrorUnknownCodePassesThrough() {
        let text = AppState.humanErrorText(LauncherBackendError.core("weird.code [some.phase]"))
        XCTAssertTrue(text.contains("weird.code"))
        XCTAssertFalse(text.contains("GRPCCore"))
    }
}
