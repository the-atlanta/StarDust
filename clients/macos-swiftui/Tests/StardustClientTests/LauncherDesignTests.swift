import XCTest
@testable import StardustClient

final class LauncherDesignTests: XCTestCase {

    func testLauncherStateMappingPreservesFields() {
        var dto = Stardust_Core_V1_LauncherStateResponse()
        dto.alive = true
        dto.pid = 4242
        dto.variant = .gpui
        dto.startedAtMs = 1_700_000_000_000
        dto.safeToStop = true
        XCTAssertEqual(
            GRPCLauncherBackend.mapLauncherState(dto),
            LauncherDesignState(alive: true, pid: 4242, variant: .gpui,
                                startedAtMs: 1_700_000_000_000, safeToStop: true))
        XCTAssertEqual(GRPCLauncherBackend.protoVariant(.macos), .macos)
        XCTAssertEqual(GRPCLauncherBackend.protoVariant(.gpui), .gpui)
        XCTAssertNil(GRPCLauncherBackend.modelVariant(.unspecified))
    }

    func testDeadStateHasNoVariant() {
        var dto = Stardust_Core_V1_LauncherStateResponse()
        dto.alive = false
        dto.variant = .macos
        let mapped = GRPCLauncherBackend.mapLauncherState(dto)
        XCTAssertFalse(mapped.alive)
        XCTAssertNil(mapped.variant)
    }

    func testMockSwitchCycleIsIdempotentThenKillsPrevious() async throws {
        let backend: any LauncherBackend = MockLauncherBackend()
        let initial = try await backend.launcherState()
        XCTAssertFalse(initial.alive)

        try await backend.registerLauncher(pid: 1234, variant: .macos)
        let registered = try await backend.launcherState()
        XCTAssertTrue(registered.alive)
        XCTAssertEqual(registered.variant, .macos)

        let again = try await backend.switchLauncher(to: .macos, force: false)
        XCTAssertEqual(again.pid, 1234)
        XCTAssertFalse(again.killedPrevious)

        let switched = try await backend.switchLauncher(to: .gpui, force: false)
        XCTAssertTrue(switched.killedPrevious)
        XCTAssertEqual(switched.variant, .gpui)
        XCTAssertNotEqual(switched.pid, 1234)
        let after = try await backend.launcherState()
        XCTAssertEqual(after.variant, .gpui)
    }

    func testLiveSwitchFailsWithoutCore() async throws {
        let backend = GRPCLauncherBackend(port: 0, timeout: .milliseconds(500))
        do {
            _ = try await backend.switchLauncher(to: .gpui, force: false)
            XCTFail("An unreachable core cannot switch design")
        } catch LauncherBackendError.unavailable {
        }
    }
}
