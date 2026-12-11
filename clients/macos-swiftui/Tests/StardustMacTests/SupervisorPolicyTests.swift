import StardustClient
import XCTest

@testable import StardustMac

/// The supervisor decision table: auto-restart only for dead/safe
/// cores; unsafe cores always go through the user offer.
@MainActor
final class SupervisorPolicyTests: XCTestCase {

    private func decide(
        connected: Bool, safe: Bool = false, protocolOK: Bool = true,
        portBusy: Bool = false, spawned: Bool = false, attemptsLeft: Bool = true
    ) -> AppState.SupervisorAction {
        AppState.supervisorDecision(
            connected: connected, safeToStop: safe, protocolOK: protocolOK,
            portBusy: portBusy, spawnedAlready: spawned, attemptsLeft: attemptsLeft)
    }

    func testConnectedCompatibleConnectsRegardlessOfSafety() {
        XCTAssertEqual(decide(connected: true, safe: true), .connect)
        XCTAssertEqual(decide(connected: true, safe: false), .connect,
                       "a working unsafe core is simply used, never touched")
    }

    func testForceReloadFloatExpiresIntoPanelState() async {
        let app = AppState(backend: MockLauncherBackend(), isMock: true)
        app.presentForceReloadOffer()
        XCTAssertTrue(app.forceReloadOffer)
        XCTAssertTrue(app.forceReloadToastVisible)
        XCTAssertEqual(app.notifications.filter(\.isForceReload).count, 1)
        // Re-presenting (new cycle) must not duplicate the record.
        app.presentForceReloadOffer()
        XCTAssertEqual(app.notifications.filter(\.isForceReload).count, 1)
        // After the float window the toast hides; the offer stays.
        try? await Task.sleep(for: .seconds(3))
        XCTAssertFalse(app.forceReloadToastVisible)
        XCTAssertTrue(app.forceReloadOffer)
        app.declineForceReload()
        XCTAssertFalse(app.forceReloadOffer)
        XCTAssertTrue(app.notifications.filter(\.isForceReload).isEmpty)
    }

    func testTraceTextFormat() {
        let now = Date(timeIntervalSince1970: 1_700_000_000)
        let entries = [
            LauncherLogEntry(timestamp: now, source: .protocol, level: .trace, target: "core", message: "probe attempt 1: -> 127.0.0.1:47627"),
            LauncherLogEntry(timestamp: now, source: .launcher, level: .info, target: "app", message: "connecting"),
        ]
        let text = CoreDownSplashView.traceText(from: entries)
        XCTAssertTrue(text.contains("[protocol] TRACE core: probe attempt 1: -> 127.0.0.1:47627"))
        XCTAssertTrue(text.contains("[launcher] INFO app: connecting"))
    }

    func testProtocolMismatchSafeRestartsUnsafeOffers() {
        XCTAssertEqual(
            decide(connected: true, safe: true, protocolOK: false), .restartSafe)
        XCTAssertEqual(
            decide(connected: true, safe: false, protocolOK: false), .offerForceReload)
    }

    func testDeadCoreSpawnsOnceThenRetriesOrGivesUp() {
        XCTAssertEqual(decide(connected: false), .spawn)
        XCTAssertEqual(decide(connected: false, spawned: true), .retryProbe)
        XCTAssertEqual(
            decide(connected: false, spawned: true, attemptsLeft: false), .giveUp)
    }

    func testHungCoreHoldingPortRetriesThenOffers() {
        XCTAssertEqual(
            decide(connected: false, portBusy: true), .retryProbe,
            "attempts remain: stay on the connecting splash, no offer yet")
        XCTAssertEqual(
            decide(connected: false, portBusy: true, attemptsLeft: false),
            .offerForceReload,
            "only after the last probe may the offer appear")
    }

    /// Flaky backend: fails two probes, third succeeds — the cycle
    /// must stay in connecting and land connected on attempt 3.
    func testFlakyBackendConnectsOnThirdAttempt() async {
        let backend = FlakyBackend(failuresBeforeSuccess: 4)  // 2 RPCs per probe × 2 failed probes
        let app = AppState(backend: backend, isMock: false)
        await app.connect()
        XCTAssertNotNil(app.coreVersion)
        XCTAssertEqual(app.totalConnectAttempts, 3, "three probes were made")
        XCTAssertNil(app.coreError)
    }

    func testAlwaysFailingBackendEndsUnavailable() async {
        let backend = FlakyBackend(failuresBeforeSuccess: Int.max)
        let app = AppState(backend: backend, isMock: false)
        await app.connect()
        XCTAssertNil(app.coreVersion)
        XCTAssertNotNil(app.coreError)
        XCTAssertEqual(app.totalConnectAttempts, 3)
        // Trace-level supervisor detail was recorded for the probes.
        let traces = ClientLogStore.shared.entries()
            .filter { $0.level == .trace && $0.message.contains("probe attempt") }
        XCTAssertFalse(traces.isEmpty, "connect probes must write trace lines")
    }
}


/// Minimal backend whose version/health fail a fixed number of
/// probes before succeeding. Only the surface `connect()` uses is
/// real; everything else falls back to protocol defaults.
final class FlakyBackend: LauncherBackend, @unchecked Sendable {
    private let failuresBeforeSuccess: Int
    private var probes = 0
    private let lock = NSLock()

    init(failuresBeforeSuccess: Int) {
        self.failuresBeforeSuccess = failuresBeforeSuccess
    }

    private func shouldFail() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        probes += 1
        return probes <= failuresBeforeSuccess
    }

    func version() async throws -> CoreVersion {
        if shouldFail() { throw LauncherBackendError.unavailable }
        return CoreVersion(core: "fake", protocolVersion: "1")
    }

    func health() async throws -> Bool {
        if shouldFail() { throw LauncherBackendError.unavailable }
        return true
    }

    func safeToStop() async throws -> Bool { true }

    func settings() async throws -> LauncherSettings { .init() }

    func updateSettings(_ patch: LauncherSettingsPatch) async throws -> LauncherSettings { .init() }

    func logs() async throws -> [LauncherLogEntry] { [] }
}
