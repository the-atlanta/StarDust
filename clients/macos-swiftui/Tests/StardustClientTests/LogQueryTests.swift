import Foundation
import XCTest
import StardustClient

final class LogQueryTests: XCTestCase {
    func testStressFixtureFiltersBothStreams() async throws {
        let file = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Fixtures/stress-logs.ndjson")
        guard FileManager.default.fileExists(atPath: file.path) else { throw XCTSkip("Stress fixture not present") }
        let entries = try await MockLauncherBackend(logFixture: file).logs()
        XCTAssertEqual(entries.count, 11_157)
        XCTAssertEqual(try LogQuery(source: .game).apply(to: entries).count, 6_890)
        XCTAssertEqual(try LogQuery(source: .launcher).apply(to: entries).count, 4_267)
        XCTAssertEqual(try LogQuery(mode: .pcre2, pattern: #"\[(?:launcher|game)\] ERROR "#).apply(to: entries).count, 1_184)
    }

    func testPCRE2ResetMatchOnUnicodeAndLiteralSearch() throws {
        let entries = [entry("prefixошибка"), entry("обычная строка")]
        XCTAssertEqual(try LogQuery(mode: .pcre2, pattern: #"prefix\Kошибка"#).apply(to: entries).map(\.message), ["prefixошибка"])
        XCTAssertEqual(try LogQuery(pattern: "ОШИБКА").apply(to: entries).map(\.message), ["prefixошибка"])
    }

    func testInvalidPatternIsNotAnEmptyResult() {
        XCTAssertThrowsError(try LogQuery(mode: .pcre2, pattern: "(").apply(to: [])) { error in
            guard case LogSearchError.invalidPattern = error else { return XCTFail("\(error)") }
        }
    }

    func testSearchResourceLimitIsNotAnEmptyResult() {
        let entries = [entry(String(repeating: "a", count: 100) + "b")]
        XCTAssertThrowsError(try LogQuery(mode: .pcre2, pattern: #"(*NO_AUTO_POSSESS)(*NO_START_OPT)test: (a+)+$"#).apply(to: entries)) { error in
            XCTAssertEqual(error as? LogSearchError, .resourceLimit)
        }
    }

    func testFiltersCombineAndBothSourcesAreIdentified() throws {
        let entries = [entry("one", source: .launcher), entry("two", level: .info), entry("three")]
        XCTAssertEqual(try LogQuery(source: .game, level: .error).apply(to: entries).map(\.message), ["three"])
        XCTAssertEqual(try LogQuery(pattern: "[launcher]").apply(to: entries).map(\.message), ["one"])
        XCTAssertEqual(try LogQuery().apply(to: entries).map(\.message), ["one", "two", "three"])
    }

    func testLevelSortKeepsChronologyAndStableTies() throws {
        let entries = [entry("info", level: .info), entry("late", time: 2), entry("early", time: 1), entry("tie", source: .launcher, time: 1)]
        XCTAssertEqual(try LogQuery(order: .level).apply(to: entries).map(\.message), ["early", "tie", "late", "info"])
    }

    func testStressFixtureSearchPerformance() throws {
        let file = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Fixtures/stress-logs.ndjson")
        guard FileManager.default.fileExists(atPath: file.path) else { throw XCTSkip("Stress fixture not present") }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .millisecondsSince1970
        let entries = try Data(contentsOf: file).split(separator: 0x0A).map { line in
            try decoder.decode(LauncherLogEntry.self, from: Data(line))
        }
        let query = LogQuery(source: .game, mode: .pcre2, pattern: "error|warn")
        measure(metrics: [XCTClockMetric()]) {
            _ = try? query.apply(to: entries)
        }
    }

    private func entry(_ message: String, source: LauncherLogSource = .game, level: LauncherLogLevel = .error, time: Double = 0) -> LauncherLogEntry {
        .init(timestamp: Date(timeIntervalSince1970: time), source: source, level: level, target: "test", message: message)
    }
}
