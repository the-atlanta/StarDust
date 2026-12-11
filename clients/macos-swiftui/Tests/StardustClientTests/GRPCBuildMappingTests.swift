import XCTest
@testable import StardustClient

/// Wire-to-model mapping for the live build/install/launch layer:
/// manifest+choices+game state → LauncherBuild, placeholder builds on
/// manifest failure, and verbatim core error text.
final class GRPCBuildMappingTests: XCTestCase {
    private func manifest() -> Stardust_Core_V1_ManifestState {
        var dto = Stardust_Core_V1_ManifestState()
        dto.serverID = "stardust"
        dto.channel = "stable"
        dto.buildKey = "main"
        dto.loader = "neoforge"
        dto.mcVersion = "1.21.1"
        return dto
    }

    private func game(_ state: String, warnings: [String] = []) -> Stardust_Core_V1_GameState {
        var dto = Stardust_Core_V1_GameState()
        dto.state = state
        dto.warnings = warnings
        return dto
    }

    func testMapBuildFull() {
        let build = GRPCLauncherBackend.mapBuild(
            manifest: manifest(), choicesPresent: true,
            game: game("running", warnings: ["core warning"]))
        XCTAssertEqual(build.name, "stardust")
        XCTAssertEqual(build.version, "main")
        XCTAssertEqual(build.minecraft, "1.21.1")
        XCTAssertEqual(build.loader, "neoforge")
        XCTAssertTrue(build.installed)
        XCTAssertTrue(build.running)
        XCTAssertEqual(build.warnings, ["core warning"])
        XCTAssertNil(build.folder)
    }

    func testMapBuildDefaultsWhenUnsent() {
        let build = GRPCLauncherBackend.mapBuild(
            manifest: manifest(), choicesPresent: nil, game: nil)
        XCTAssertFalse(build.installed)
        XCTAssertFalse(build.running)
        XCTAssertTrue(build.warnings.isEmpty)
    }

    func testMapBuildEmptyServerIDFallsBackToStardustName() {
        var dto = manifest()
        dto.serverID = ""
        let build = GRPCLauncherBackend.mapBuild(manifest: dto, choicesPresent: false, game: nil)
        XCTAssertEqual(build.name, "Stardust")
    }

    func testPlaceholderBuildCarriesErrorTextFirst() {
        let build = GRPCLauncherBackend.placeholderBuild(
            errorText: "network_transient: boom", running: false, warnings: ["w1"])
        XCTAssertEqual(build.name, "Stardust")
        XCTAssertFalse(build.installed)
        XCTAssertEqual(build.warnings.first, "network_transient: boom")
        XCTAssertTrue(build.warnings.contains("w1"))
    }

    func testChoicesInstalledRequiresEnabledPresent() {
        var response = Stardust_Core_V1_ModChoicesResponse()
        XCTAssertFalse(GRPCLauncherBackend.choicesInstalled(response))
        var choice = Stardust_Core_V1_ModChoiceInfo()
        choice.enabled = true
        choice.present = true
        response.choices = [choice]
        XCTAssertTrue(GRPCLauncherBackend.choicesInstalled(response))
        // Enabled but absent → not installed.
        response.choices[0].present = false
        XCTAssertFalse(GRPCLauncherBackend.choicesInstalled(response))
        // Disabled and absent (never downloaded) → still installed.
        response.choices[0].enabled = false
        XCTAssertTrue(GRPCLauncherBackend.choicesInstalled(response))
    }

    func testErrorInfoTextVerbatim() {
        var info = Stardust_Core_V1_ErrorInfo()
        info.kind = .unauthorized
        info.code = "modpack.no_token"
        info.phase = "auth"
        XCTAssertEqual(GRPCLauncherBackend.errorInfoText(info), "modpack.no_token [auth]")
        info.code = ""
        info.phase = ""
        XCTAssertEqual(GRPCLauncherBackend.errorInfoText(info), "unauthorized")
        XCTAssertNil(GRPCLauncherBackend.errorInfoText(nil))
    }

    func testFinishOperationOutcomes() throws {
        var ok = Stardust_Core_V1_OperationSnapshot()
        ok.state = "succeeded"
        XCTAssertEqual(try GRPCLauncherBackend.finishOperation(ok).state, "succeeded")

        var failed = Stardust_Core_V1_OperationSnapshot()
        failed.state = "failed"
        failed.phase = "sync.download"
        var info = Stardust_Core_V1_ErrorInfo()
        info.code = "sync.already_running"
        info.kind = .busy
        failed.error = info
        XCTAssertThrowsError(try GRPCLauncherBackend.finishOperation(failed)) { error in
            XCTAssertEqual(error as? LauncherBackendError, .core("sync.already_running [sync.download]"))
        }

        var cancelled = Stardust_Core_V1_OperationSnapshot()
        cancelled.state = "cancelled"
        XCTAssertThrowsError(try GRPCLauncherBackend.finishOperation(cancelled)) { error in
            XCTAssertTrue(error is CancellationError)
        }

        XCTAssertThrowsError(try GRPCLauncherBackend.finishOperation(nil)) { error in
            XCTAssertEqual(error as? LauncherBackendError,
                           .core("operation stream ended without a snapshot"))
        }
    }

    func testActiveGameStates() {
        XCTAssertTrue(GRPCLauncherBackend.isActiveGameState("running"))
        XCTAssertTrue(GRPCLauncherBackend.isActiveGameState("preparing_runtime"))
        XCTAssertFalse(GRPCLauncherBackend.isActiveGameState("idle"))
        XCTAssertFalse(GRPCLauncherBackend.isActiveGameState("exited_normal"))
        XCTAssertFalse(GRPCLauncherBackend.isActiveGameState("failed"))
    }
}

extension GRPCBuildMappingTests {
    func testMapServerStatusFields() {
        var dto = Stardust_Core_V1_ServerStatusInfo()
        dto.pingMs = 37
        dto.online = true
        dto.playersOnline = 3
        dto.playersMax = 20
        dto.tps = 19.9
        dto.mspt = 12.5
        dto.playerNames = ["Nikki", "Kai", "Mira"]
        let mapped = GRPCLauncherBackend.mapServerStatus(dto)
        XCTAssertEqual(mapped.pingMs, 37)
        XCTAssertEqual(mapped.online, true)
        XCTAssertEqual(mapped.playersOnline, 3)
        XCTAssertEqual(mapped.playersMax, 20)
        XCTAssertEqual(mapped.tps, 19.9)
        XCTAssertEqual(mapped.mspt, 12.5)
        XCTAssertEqual(mapped.playerNames, ["Nikki", "Kai", "Mira"])
        XCTAssertNil(mapped.rssMB)
        XCTAssertNil(mapped.uptime)
    }

    func testMapServerStatusAbsent() {
        let mapped = GRPCLauncherBackend.mapServerStatus(nil)
        XCTAssertNil(mapped.pingMs)
        XCTAssertNil(mapped.playersOnline)
        XCTAssertTrue(mapped.playerNames.isEmpty)
        XCTAssertTrue(mapped.unavailableReason.isEmpty)
    }

    func testMapEndpointMapping() {
        var dto = Stardust_Core_V1_MapEndpointResponse()
        dto.enabled = true
        dto.proxyURL = "http://127.0.0.1:54321/map/"
        let mapped = GRPCLauncherBackend.mapMapEndpoint(dto)
        XCTAssertTrue(mapped.enabled)
        XCTAssertEqual(mapped.proxyURL, "http://127.0.0.1:54321/map/")
    }
}

extension GRPCBuildMappingTests {
    func testResolvedKeyComesFromManifest() {
        var dto = Stardust_Core_V1_ManifestState()
        dto.serverID = "stardust"
        dto.buildKey = "8"
        dto.loader = "fabric"
        dto.channel = "stable"
        let key = GRPCLauncherBackend.resolvedKey(manifest: dto)
        XCTAssertEqual(key.serverID, "stardust")
        XCTAssertEqual(key.buildKey, "8")
        XCTAssertEqual(key.loader, "fabric")
        XCTAssertEqual(key.channel, "stable")
    }

    func testResolvedKeyFallsBackToProvisionalWhenEmpty() {
        let key = GRPCLauncherBackend.resolvedKey(manifest: Stardust_Core_V1_ManifestState())
        XCTAssertEqual(key.serverID, GRPCLauncherBackend.instanceServerID)
        XCTAssertEqual(key.buildKey, GRPCLauncherBackend.instanceBuildKey)
        XCTAssertEqual(key.loader, GRPCLauncherBackend.instanceLoader)
        XCTAssertEqual(key.channel, GRPCLauncherBackend.instanceChannel)
    }
}
