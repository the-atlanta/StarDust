import Foundation
import StardustClient
import XCTest

@testable import StardustMac

/// Recording fake reporter for manager-level tests.
final class RecordingReporter: TelemetryReporter, @unchecked Sendable {
    private let lock = NSLock()
    private var recordedErrors: [CapturedTelemetryError] = []
    private var recordedMessages: [(TelemetryLogLevel, String, String)] = []
    private var flushCountValue = 0

    var errors: [CapturedTelemetryError] {
        lock.lock()
        defer { lock.unlock() }
        return recordedErrors
    }

    var messages: [(TelemetryLogLevel, String, String)] {
        lock.lock()
        defer { lock.unlock() }
        return recordedMessages
    }

    var flushCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return flushCountValue
    }

    func captureError(_ error: CapturedTelemetryError) {
        lock.lock()
        recordedErrors.append(error)
        lock.unlock()
    }

    func captureMessage(level: TelemetryLogLevel, target: String, message: String) {
        lock.lock()
        recordedMessages.append((level, target, message))
        lock.unlock()
    }

    func flush(timeout: TimeInterval) {
        lock.lock()
        flushCountValue += 1
        lock.unlock()
    }
}

final class TelemetryManagerTests: XCTestCase {
    private func makeRustrakManager(reporter: RecordingReporter) -> TelemetryManager {
        TelemetryManager(
            config: TelemetryConfig(
                backend: .rustrak,
                rustrakDsn: "http://publickey@127.0.0.1:9000/1",
                logThreshold: .trace),
            component: "test",
            hyperdxReporter: nil,
            rustrakReporter: reporter)
    }

    /// Poll a condition on this thread until it holds or the deadline passes.
    private func waitUntil(timeout: TimeInterval = 5, _ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return true }
            Thread.sleep(forTimeInterval: 0.01)
        }
        return condition()
    }

    // MARK: - Uncaught exception routing (Critical 2)

    func testUncaughtExceptionHandlerRoutesIntoManagerQueue() {
        let reporter = RecordingReporter()
        let manager = makeRustrakManager(reporter: reporter)
        let exception = NSException(
            name: NSExceptionName("TestBoomException"),
            reason: "fabricated reason",
            userInfo: nil)
        TelemetryManager.handleUncaughtException(exception, routingTo: manager)
        XCTAssertTrue(waitUntil { !reporter.errors.isEmpty }, "manager should receive the exception event")
        let captured = reporter.errors.first
        XCTAssertEqual(captured?.typeName, "TestBoomException")
        XCTAssertEqual(captured?.message, "fabricated reason")
        XCTAssertEqual(captured?.context, "uncaughtException")
    }

    // MARK: - ClientLogStore seam (Important 11)

    func testClientLogStoreOnRecordSeamReceivesAppends() {
        let box = SeamBox()
        ClientLogStore.shared.removeAll()
        ClientLogStore.onRecord = { entry in box.append(entry) }
        defer {
            ClientLogStore.onRecord = nil
            ClientLogStore.shared.removeAll()
        }
        ClientLogStore.shared.append(
            source: .launcher, level: .error, target: "seam-target", message: "seam-probe")
        let received = box.entries
        XCTAssertEqual(received.count, 1)
        XCTAssertEqual(received.first?.message, "seam-probe")
        XCTAssertEqual(received.first?.target, "seam-target")
    }

    func testTelemetryLevelMappingFromLauncherLevels() {
        XCTAssertEqual(TelemetryManager.telemetryLevel(for: .error), .error)
        XCTAssertEqual(TelemetryManager.telemetryLevel(for: .warn), .warn)
        XCTAssertEqual(TelemetryManager.telemetryLevel(for: .info), .info)
        XCTAssertEqual(TelemetryManager.telemetryLevel(for: .debug), .debug)
        XCTAssertEqual(TelemetryManager.telemetryLevel(for: .trace), .trace)
        XCTAssertEqual(TelemetryManager.telemetryLevel(for: .unknown), .warn)
    }

    // MARK: - Bounded sync flush (Critical 3 helper)

    func testFlushSyncFlushesActiveReporter() {
        let reporter = RecordingReporter()
        let manager = makeRustrakManager(reporter: reporter)
        manager.captureMessage(level: .error, target: "t", message: "flush-probe")
        XCTAssertTrue(waitUntil { reporter.messages.count == 1 })
        manager.flushSync(timeout: 2)
        XCTAssertGreaterThanOrEqual(reporter.flushCount, 1)
    }

    // MARK: - flushSync from the main thread (finding 3)

    func testFlushSyncFromMainThreadPumpsMainQueue() {
        let reporter = MainQueueFlushReporter()
        let manager = TelemetryManager(
            config: TelemetryConfig(
                backend: .rustrak,
                rustrakDsn: "http://publickey@127.0.0.1:9000/1",
                logThreshold: .trace),
            component: "test",
            hyperdxReporter: nil,
            rustrakReporter: reporter)
        manager.captureMessage(level: .error, target: "t", message: "main-flush-probe")
        XCTAssertTrue(waitUntil { reporter.messageCount == 1 })
        // Runs on the main thread (XCTest default). The fake reporter's
        // flush can only complete after a main-queue block executes, so
        // flushSync must pump the runloop instead of blocking it. The
        // assertion right after the call (no grace poll) proves the
        // block ran before flushSync returned.
        manager.flushSync(timeout: 5)
        XCTAssertTrue(reporter.didFlushOnMain)
    }

    // MARK: - Explicit-mode selection with nil injections (regression)

    func testExplicitHyperDxModeWithNilInjectionSelectsHyperDx() {
        let manager = TelemetryManager(config: TelemetryConfig(
            backend: .hyperdx,
            hyperdxEndpoint: "http://127.0.0.1:4318",
            hyperdxApiKey: "test-key"))
        XCTAssertEqual(manager.currentBackend, .hyperdx)
    }

    func testExplicitRustrakModeWithNilInjectionSelectsRustrak() {
        let manager = TelemetryManager(config: TelemetryConfig(
            backend: .rustrak,
            rustrakDsn: "http://publickey@127.0.0.1:9000/1"))
        XCTAssertEqual(manager.currentBackend, .rustrak)
    }

    func testExplicitHyperDxModeWithoutEndpointSelectsOff() {
        let manager = TelemetryManager(config: TelemetryConfig(backend: .hyperdx))
        XCTAssertEqual(manager.currentBackend, .off)
    }

    // MARK: - start() idempotency

    func testStartIsIdempotentAndKeepsFirstConfiguration() {
        let first = TelemetryManager.start(
            config: TelemetryConfig(backend: .off), component: "idem-first")
        let backendAfterFirst = first.currentBackend
        let second = TelemetryManager.start(
            config: TelemetryConfig(
                backend: .hyperdx,
                hyperdxEndpoint: "http://127.0.0.1:4318",
                hyperdxApiKey: "test-key"),
            component: "idem-second")
        XCTAssertTrue(first === second)
        XCTAssertEqual(second.currentBackend, backendAfterFirst)
        XCTAssertEqual(second.component, first.component)
    }

    // MARK: - Queue cap and probe-driven selection

    func testQueueCapDropsOldestAndDrainsOnProbeSelection() {
        let gate = ProbeGate()
        let reporter = RecordingReporter()
        let manager = TelemetryManager(
            config: TelemetryConfig(
                backend: .auto,
                rustrakDsn: "http://publickey@127.0.0.1:9000/1",
                recheckInterval: 1,
                logThreshold: .trace),
            component: "test",
            hyperdxReporter: nil,
            rustrakReporter: reporter,
            hyperdxAlive: { gate.hyperdxAlive() },
            rustrakAlive: { gate.rustrakAlive() })
        for index in 0..<260 {
            manager.captureMessage(level: .warn, target: "t", message: "m\(index)")
        }
        XCTAssertEqual(manager.queuedEventCount, 256)
        gate.rustrak = true
        XCTAssertTrue(waitUntil(timeout: 15) { reporter.messages.count == 256 })
        XCTAssertEqual(manager.currentBackend, .rustrak)
        XCTAssertEqual(reporter.messages.first?.2, "m4", "oldest four dropped")
        XCTAssertEqual(reporter.messages.last?.2, "m259")
    }

    func testProbeLoopSelectsHyperDxWhenAlive() {
        let gate = ProbeGate()
        let hyperdx = RecordingReporter()
        let rustrak = RecordingReporter()
        let manager = TelemetryManager(
            config: TelemetryConfig(
                backend: .auto,
                hyperdxEndpoint: "http://127.0.0.1:4318",
                hyperdxApiKey: "test-key",
                rustrakDsn: "http://publickey@127.0.0.1:9000/1",
                recheckInterval: 1,
                logThreshold: .trace),
            component: "test",
            hyperdxReporter: hyperdx,
            rustrakReporter: rustrak,
            hyperdxAlive: { gate.hyperdxAlive() },
            rustrakAlive: { gate.rustrakAlive() })
        manager.captureMessage(level: .warn, target: "t", message: "probe-probe")
        gate.hyperdx = true
        XCTAssertTrue(waitUntil(timeout: 15) { hyperdx.messages.count == 1 })
        XCTAssertEqual(manager.currentBackend, .hyperdx)
        XCTAssertEqual(rustrak.messages.count, 0)
    }

}

private final class SeamBox: @unchecked Sendable {
    private let lock = NSLock()
    private var stored: [LauncherLogEntry] = []

    var entries: [LauncherLogEntry] {
        lock.lock()
        defer { lock.unlock() }
        return stored
    }

    func append(_ entry: LauncherLogEntry) {
        lock.lock()
        stored.append(entry)
        lock.unlock()
    }
}

/// Controllable probe results for manager tests.
final class ProbeGate: @unchecked Sendable {
    private let lock = NSLock()
    private var hyperdxValue = false
    private var rustrakValue = false

    var hyperdx: Bool {
        get { lock.lock(); defer { lock.unlock() }; return hyperdxValue }
        set { lock.lock(); hyperdxValue = newValue; lock.unlock() }
    }

    var rustrak: Bool {
        get { lock.lock(); defer { lock.unlock() }; return rustrakValue }
        set { lock.lock(); rustrakValue = newValue; lock.unlock() }
    }

    func hyperdxAlive() -> Bool { hyperdx }
    func rustrakAlive() -> Bool { rustrak }
}

/// Reporter whose flush only completes after a main-queue block runs —
/// models Rustrak captures pending on the main queue at termination.
final class MainQueueFlushReporter: TelemetryReporter, @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    private var flushedOnMain = false

    var messageCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return count
    }

    var didFlushOnMain: Bool {
        lock.lock()
        defer { lock.unlock() }
        return flushedOnMain
    }

    func captureError(_ error: CapturedTelemetryError) {}

    func captureMessage(level: TelemetryLogLevel, target: String, message: String) {
        lock.lock()
        count += 1
        lock.unlock()
    }

    func flush(timeout: TimeInterval) {
        let semaphore = DispatchSemaphore(value: 0)
        DispatchQueue.main.async { [self] in
            lock.lock()
            flushedOnMain = true
            lock.unlock()
            semaphore.signal()
        }
        _ = semaphore.wait(timeout: .now() + timeout)
    }
}
