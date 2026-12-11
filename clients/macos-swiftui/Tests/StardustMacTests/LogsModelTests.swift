import Foundation
import StardustClient
import XCTest

@testable import StardustMac

/// Tests for the "Regex Support" checkbox mapping in the log viewer.
@MainActor
final class LogsModelTests: XCTestCase {
    func testRegexEnabledMapsToQueryMode() {
        let model = LogsModel()
        XCTAssertFalse(model.regexEnabled)
        XCTAssertEqual(model.query.mode, .text)

        model.regexEnabled = true
        XCTAssertTrue(model.regexEnabled)
        XCTAssertEqual(model.query.mode, .pcre2)

        model.regexEnabled = false
        XCTAssertEqual(model.query.mode, .text)
    }

    func testCheckboxOffTreatsPatternLiterally() async {
        let model = LogsModel()
        model.entries = [entry("a+b"), entry("aaab")]
        model.isLoading = false
        model.query.pattern = "a+b"

        await model.updateOutput()

        XCTAssertNil(model.searchError)
        XCTAssertEqual(model.output.count, 1)
        XCTAssertTrue(model.output.text.contains("a+b"))
        XCTAssertFalse(model.output.text.contains("aaab"))
    }

    func testInvalidRegexSurfacesAnErrorInsteadOfEmptyOutput() async {
        let model = LogsModel()
        model.entries = [entry("anything")]
        model.isLoading = false
        model.regexEnabled = true
        model.query.pattern = "("

        await model.updateOutput()

        XCTAssertNotNil(model.searchError, "An invalid pattern must surface an inline error")
        XCTAssertEqual(model.output.count, 0)
        XCTAssertEqual(model.completedQuery, model.query)
    }

    private func entry(_ message: String, source: LauncherLogSource = .game) -> LauncherLogEntry {
        .init(timestamp: Date(timeIntervalSince1970: 0), source: source, level: .info, target: "test", message: message)
    }
}

extension LogsModelTests {
    func testLocalEntriesMergeAndFilterBySource() async {
        let store = ClientLogStore(capacity: 10)
        store.append(source: .launcher, level: .info, target: "app", message: "local launcher line")
        store.append(source: .protocol, level: .warn, target: "grpc", message: "local protocol line")
        let model = LogsModel()
        model.entries = [
            entry("core line", source: .core),
            entry("game line", source: .game),
        ] + store.entries()
        model.isLoading = false

        model.query.source = .protocol
        await model.updateOutput()
        XCTAssertEqual(model.output.count, 1)
        XCTAssertTrue(model.output.text.contains("local protocol line"))

        model.query.source = .launcher
        await model.updateOutput()
        XCTAssertEqual(model.output.count, 1)
        XCTAssertTrue(model.output.text.contains("local launcher line"))

        model.query.source = nil
        await model.updateOutput()
        XCTAssertEqual(model.output.count, 4)
    }

    func testLoadFailureKeepsLocalEntries() async {
        ClientLogStore.shared.append(
            source: .launcher, level: .info, target: "app", message: "offline marker")
        let model = LogsModel()
        await model.load(from: FailingLogsBackend())
        XCTAssertNotNil(model.loadError)
        XCTAssertTrue(
            model.entries.contains { $0.message == "offline marker" },
            "local entries survive core failure")
        XCTAssertFalse(model.loadError?.contains("GRPCCore") ?? true)
    }
}

private struct FailingLogsBackend: LauncherBackend {
    func version() async throws -> CoreVersion { throw LauncherBackendError.unavailable }
    func health() async throws -> Bool { throw LauncherBackendError.unavailable }
    func settings() async throws -> LauncherSettings { throw LauncherBackendError.unavailable }
    func updateSettings(_ patch: LauncherSettingsPatch) async throws -> LauncherSettings { throw LauncherBackendError.unavailable }
    func logs() async throws -> [LauncherLogEntry] { throw LauncherBackendError.unavailable }
}
