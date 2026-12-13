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

/// Fake Sentry hub: captures arriving before the async "hub install"
/// lands are counted as dropped, exactly like the real SDK race.
final class FakeSentryHub: @unchecked Sendable {
    private let lock = NSLock()
    private var enabledValue = false
    private var capturedCountValue = 0
    private var droppedCountValue = 0
    private var starterCallsValue = 0

    var capturedCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return capturedCountValue
    }

    var droppedCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return droppedCountValue
    }

    var starterCalls: Int {
        lock.lock()
        defer { lock.unlock() }
        return starterCallsValue
    }

    var isEnabled: Bool {
        lock.lock()
        defer { lock.unlock() }
        return enabledValue
    }

    func noteStarterCall() {
        lock.lock()
        starterCallsValue += 1
        lock.unlock()
    }

    func installHub() {
        lock.lock()
        enabledValue = true
        lock.unlock()
    }

    func capture() {
        lock.lock()
        if enabledValue {
            capturedCountValue += 1
        } else {
            droppedCountValue += 1
        }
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

    // MARK: - Rustrak first-capture race (Critical 1) and pinning (Important 7)

    func testRustrakCapturesImmediatelyAfterCreationAllArrive() {
        let hub = FakeSentryHub()
        let queue = DispatchQueue(label: "test.rustrak.workqueue")
        let state = RustrakReporter.StartState()
        let reporter = RustrakReporter(
            dsn: "http://publickey@127.0.0.1:9000/1",
            component: "test",
            threshold: .trace,
            starter: {
                hub.noteStarterCall()
                // Simulate SentrySDK.start installing its hub asynchronously.
                queue.async { hub.installHub() }
            },
            enabledCheck: { hub.isEnabled },
            captureAction: { _, _ in hub.capture() },
            flushAction: { _ in },
            workQueue: queue,
            state: state)
        XCTAssertNotNil(reporter)
        guard let reporter else { return }

        let total = 20
        DispatchQueue.concurrentPerform(iterations: total) { _ in
            reporter.captureMessage(level: .error, target: "t", message: "race-probe")
        }
        XCTAssertTrue(
            waitUntil(timeout: 10) { hub.capturedCount == total },
            "captured=\(hub.capturedCount) dropped=\(hub.droppedCount)")
        XCTAssertEqual(hub.droppedCount, 0)
        XCTAssertEqual(hub.starterCalls, 1)
    }

    // MARK: - Stored stacktrace frames (Important 5)

    func testRustrakStacktraceFramesFromSymbolsAreOldestFirst() {
        let symbols = [
            "0   StardustMac   0x0000000104a2b3c4 captureError() + 44",
            "1   libsystem_pthread.dylib   0x00007fff204a63c0 _pthread_start + 148",
        ].joined(separator: "\n")
        let stacktrace = RustrakReporter.stacktrace(fromSymbols: symbols)
        XCTAssertNotNil(stacktrace)
        XCTAssertEqual(stacktrace?.frames.count, 2)
        XCTAssertEqual(stacktrace?.frames.first?.function, "_pthread_start")
        XCTAssertEqual(stacktrace?.frames.first?.module, "libsystem_pthread.dylib")
        XCTAssertEqual(stacktrace?.frames.first?.instructionAddress, "0x00007fff204a63c0")
        XCTAssertEqual(stacktrace?.frames.last?.function, "captureError()")
        XCTAssertNil(RustrakReporter.stacktrace(fromSymbols: ""))
        XCTAssertNil(RustrakReporter.stacktrace(fromSymbols: "garbage line"))
    }

    func testRustrakSecondReporterWithDifferentDSNKeepsFirstStart() {
        let hub = FakeSentryHub()
        let queue = DispatchQueue(label: "test.rustrak.pinning")
        let state = RustrakReporter.StartState()
        func makeReporter(dsn: String) -> RustrakReporter? {
            RustrakReporter(
                dsn: dsn,
                component: "test",
                threshold: .warn,
                starter: {
                    hub.noteStarterCall()
                    queue.async { hub.installHub() }
                },
                enabledCheck: { hub.isEnabled },
                captureAction: { _, _ in hub.capture() },
                flushAction: { _ in },
                workQueue: queue,
                state: state)
        }
        let first = makeReporter(dsn: "http://key-one@127.0.0.1:9000/1")
        let second = makeReporter(dsn: "http://key-two@127.0.0.1:9000/2")
        XCTAssertNotNil(first)
        XCTAssertNotNil(second)
        first?.captureMessage(level: .error, target: "t", message: "first")
        second?.captureMessage(level: .error, target: "t", message: "second")
        XCTAssertTrue(waitUntil(timeout: 10) { hub.capturedCount == 2 })
        XCTAssertEqual(hub.starterCalls, 1, "second DSN must not start the SDK again")
        XCTAssertEqual(hub.droppedCount, 0)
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
