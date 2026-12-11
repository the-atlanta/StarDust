import StardustClient
import XCTest

@testable import StardustMac

/// Pins the unified cross-client developer-dump schema: common keys
/// first in a fixed order, client-specific keys after, grow-only.
@MainActor
final class DeveloperInfoTests: XCTestCase {

    private func keys(app: AppState) -> [String] {
        SettingsDeveloperInfo.lines(app: app).map { line in
            String(line.split(separator: ":", maxSplits: 1).first ?? "")
                .trimmingCharacters(in: .whitespaces)
        }
    }

    func testKeyOrderMatchesUnifiedSchema() {
        let app = AppState(backend: MockLauncherBackend(), isMock: true)
        XCTAssertEqual(keys(app: app), [
            "app.version", "app.channel",
            "core.version", "core.protocol", "core.change_id", "core.demo_mode",
            "core.connection.state", "core.connection.address", "core.connection.ping_ms",
            "session.username", "session.authenticated",
            "build.name", "build.minecraft", "build.loader", "build.mods", "build.channel",
            "data.mode", "data_dir.app", "data_dir.core",
            "os", "arch",
            "deps.grpc-swift", "deps.grpc-swift-protobuf", "deps.swift-protobuf",
            "deploy.target",
            "achievements.available", "achievements.source", "skin.model",
            "operation", "operation.errors", "developer.mode", "logs.ingest_state",
        ])
    }

    func testValuesAreHonestInMock() {
        let app = AppState(backend: MockLauncherBackend(), isMock: true)
        let text = SettingsDeveloperInfo.text(app: app)
        XCTAssertTrue(text.contains("core.change_id"), "change_id present (dash until core sends it)")
        XCTAssertTrue(text.contains("data.mode"))
        XCTAssertTrue(text.contains("mock (in-process)"))
        XCTAssertFalse(text.contains("net.core_address"), "legacy net.* keys replaced by core.connection.*")
        XCTAssertFalse(text.contains("libs.grpc-swift"), "legacy libs.* keys replaced by deps.*")
    }
}
