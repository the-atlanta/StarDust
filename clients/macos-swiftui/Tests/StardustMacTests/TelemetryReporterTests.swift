import Foundation
import OpenTelemetryApi
import OpenTelemetrySdk
import XCTest

@testable import StardustMac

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


final class TelemetryReporterTests: XCTestCase {
    private func waitUntil(timeout: TimeInterval = 5, _ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return true }
            Thread.sleep(forTimeInterval: 0.01)
        }
        return condition()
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

    // MARK: - JSON exporter wire behavior (URLProtocol stub)

    func testJsonExporterPostsOTLPJSONToLogsPathWithVerbatimAuthorization() throws {
        StubURLProtocol.reset()
        let exporter = JsonOtlpLogExporter(
            endpoint: URL(string: "https://hyperdx.example:4318/v1/logs")!,
            apiKey: "sentinel-api-key",
            timeout: 5,
            session: URLSession(configuration: StubURLProtocol.sessionConfiguration))
        let record = ReadableLogRecord(
            resource: Resource(attributes: ["service.name": .string("swiftui")]),
            instrumentationScopeInfo: InstrumentationScopeInfo(name: "swiftui"),
            timestamp: Date(timeIntervalSince1970: 1_700_000_000),
            severity: .error,
            body: .string("boom"),
            attributes: ["exception.type": .string("BoomError")])
        let result = exporter.export(logRecords: [record], explicitTimeout: 5)
        XCTAssertEqual(String(describing: result), "success")
        let request = try XCTUnwrap(StubURLProtocol.capturedRequest)
        XCTAssertEqual(request.url?.path, "/v1/logs")
        XCTAssertEqual(request.value(forHTTPHeaderField: "authorization"), "sentinel-api-key")
        XCTAssertEqual(request.value(forHTTPHeaderField: "Content-Type"), "application/json")
        let body = try XCTUnwrap(StubURLProtocol.capturedBody)
        let json = try XCTUnwrap(
            JSONSerialization.jsonObject(with: body) as? [String: Any])
        let resourceLogs = try XCTUnwrap(json["resourceLogs"] as? [[String: Any]])
        XCTAssertEqual(resourceLogs.count, 1)
        let scopeLogs = try XCTUnwrap(resourceLogs[0]["scopeLogs"] as? [[String: Any]])
        let records = try XCTUnwrap(scopeLogs[0]["logRecords"] as? [[String: Any]])
        XCTAssertEqual(records.count, 1)
        XCTAssertEqual(records[0]["severityText"] as? String, "ERROR")
        XCTAssertEqual(
            (records[0]["body"] as? [String: Any])?["stringValue"] as? String, "boom")
    }

    // MARK: - beforeSend threshold predicate

    func testBeforeSendThresholdPredicateMatrix() {
        // SentryLevel raw values: none=0 debug=1 info=2 warning=3 error=4 fatal=5.
        XCTAssertFalse(RustrakReporter.passesThreshold(eventLevelRawValue: 0, thresholdRawValue: 1))
        XCTAssertTrue(RustrakReporter.passesThreshold(eventLevelRawValue: 1, thresholdRawValue: 1))
        XCTAssertTrue(RustrakReporter.passesThreshold(eventLevelRawValue: 4, thresholdRawValue: 1))
        XCTAssertFalse(RustrakReporter.passesThreshold(eventLevelRawValue: 2, thresholdRawValue: 3))
        XCTAssertTrue(RustrakReporter.passesThreshold(eventLevelRawValue: 3, thresholdRawValue: 3))
        XCTAssertFalse(RustrakReporter.passesThreshold(eventLevelRawValue: 3, thresholdRawValue: 4))
        XCTAssertTrue(RustrakReporter.passesThreshold(eventLevelRawValue: 5, thresholdRawValue: 4))
    }

    // MARK: - Reporter-level flush reaches the SDK flush path

    func testRustrakReporterFlushAfterStartCallsFlushAction() {
        let hub = FakeSentryHub()
        let queue = DispatchQueue(label: "test.rustrak.flush")
        let state = RustrakReporter.StartState()
        let flushBox = FlushCounter()
        let reporter = RustrakReporter(
            dsn: "http://publickey@127.0.0.1:9000/1",
            component: "test",
            threshold: .warn,
            starter: {
                hub.noteStarterCall()
                queue.async { hub.installHub() }
            },
            enabledCheck: { hub.isEnabled },
            captureAction: { _, _ in hub.capture() },
            flushAction: { _ in flushBox.increment() },
            workQueue: queue,
            state: state)
        XCTAssertNotNil(reporter)
        reporter?.captureMessage(level: .error, target: "t", message: "flush-me")
        reporter?.flush(timeout: 5)
        XCTAssertEqual(flushBox.count, 1)
        XCTAssertEqual(hub.starterCalls, 1)
        XCTAssertTrue(waitUntil(timeout: 10) { hub.capturedCount == 1 })
    }
}

private final class FlushCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var stored = 0

    var count: Int {
        lock.lock()
        defer { lock.unlock() }
        return stored
    }

    func increment() {
        lock.lock()
        stored += 1
        lock.unlock()
    }
}

/// URLProtocol stub capturing the outgoing request and answering 200.
final class StubURLProtocol: URLProtocol {
    private final class RequestBox: @unchecked Sendable {
        var request: URLRequest?
        var body: Data?
    }

    private static let lock = NSLock()
    private static let box = RequestBox()

    static var capturedRequest: URLRequest? {
        lock.lock()
        defer { lock.unlock() }
        return box.request
    }

    static var capturedBody: Data? {
        lock.lock()
        defer { lock.unlock() }
        return box.body
    }

    static var sessionConfiguration: URLSessionConfiguration {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [StubURLProtocol.self]
        return configuration
    }

    static func reset() {
        lock.lock()
        box.request = nil
        box.body = nil
        lock.unlock()
    }

    override class func canInit(with request: URLRequest) -> Bool { true }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        // URLSession may deliver the body via httpBodyStream instead of
        // httpBody when a custom protocol is involved; drain both.
        var body = request.httpBody
        if body == nil, let stream = request.httpBodyStream {
            stream.open()
            var data = Data()
            var buffer = [UInt8](repeating: 0, count: 8192)
            while stream.hasBytesAvailable {
                let read = stream.read(&buffer, maxLength: buffer.count)
                if read <= 0 { break }
                data.append(buffer, count: read)
            }
            stream.close()
            body = data
        }
        Self.lock.lock()
        Self.box.request = request
        Self.box.body = body
        Self.lock.unlock()
        guard let url = request.url,
            let response = HTTPURLResponse(
                url: url, statusCode: 200, httpVersion: nil, headerFields: nil)
        else { return }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data())
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}
