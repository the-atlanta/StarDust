import XCTest

@testable import StardustMac

/// Tests for the persisted preferences and process configuration.
@MainActor
final class LauncherPreferencesTests: XCTestCase {
    // XCTest's setUp/tearDown hooks are non-isolated; the suite is created
    // and torn down on the test thread only, so it is safe to share here.
    nonisolated(unsafe) private var suiteName: String!
    nonisolated(unsafe) private var defaults: UserDefaults!

    override func setUp() {
        super.setUp()
        suiteName = "com.stardust.tests.\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: suiteName)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suiteName)
        super.tearDown()
    }

    func testValuesRoundTripThroughDefaults() {
        let store = LauncherPreferences(defaults: defaults)
        store.memoryGB = 8
        store.javaProvider = .zulu
        store.proxyMode = .socks5
        store.downloadConcurrency = 4
        store.followsLog = false
        store.autoUpdate = false
        store.betaUpdates = true

        let reloaded = LauncherPreferences(defaults: defaults)
        XCTAssertEqual(reloaded.memoryGB, 8)
        XCTAssertEqual(reloaded.javaProvider, .zulu)
        XCTAssertEqual(reloaded.proxyMode, .socks5)
        XCTAssertEqual(reloaded.downloadConcurrency, 4)
        XCTAssertEqual(reloaded.followsLog, false)
        XCTAssertEqual(reloaded.autoUpdate, false)
        XCTAssertEqual(reloaded.betaUpdates, true)
    }

    func testResetRestoresDefaults() {
        let store = LauncherPreferences(defaults: defaults)
        store.memoryGB = 16
        store.javaProvider = .custom
        store.reset()

        let reloaded = LauncherPreferences(defaults: defaults)
        XCTAssertEqual(reloaded.memoryGB, 6)
        XCTAssertEqual(reloaded.javaProvider, .automatic)
        XCTAssertEqual(reloaded.downloadConcurrency, 8)
        XCTAssertEqual(reloaded.followsLog, true)
    }

    func testJvmArgumentsRoundTripAndReset() {
        let store = LauncherPreferences(defaults: defaults)
        XCTAssertEqual(store.jvmArguments, "")
        store.jvmArguments = "-Xmx8G -XX:+UseG1GC"

        let reloaded = LauncherPreferences(defaults: defaults)
        XCTAssertEqual(reloaded.jvmArguments, "-Xmx8G -XX:+UseG1GC")

        reloaded.reset()
        XCTAssertEqual(LauncherPreferences(defaults: defaults).jvmArguments, "")
    }

    func testEnvironmentParsesMockAndFixture() {
        let fixture = "/tmp/logs.ndjson"
        let environment = AppEnvironment(
            arguments: ["Stardust", "--mock"],
            environment: ["STARDUST_MOCK_LOG_FIXTURE": fixture]
        )
        XCTAssertTrue(environment.isMock)
        XCTAssertEqual(environment.logFixtureURL, URL(filePath: fixture))

        let live = AppEnvironment(arguments: ["Stardust"], environment: [:])
        XCTAssertFalse(live.isMock)
        XCTAssertNil(live.logFixtureURL)
    }
}
