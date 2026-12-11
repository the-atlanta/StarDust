import StardustClient
import XCTest

@testable import StardustMac

/// Tests for the launch flow state machine (loading → welcome → login → main).
@MainActor
final class FlowPhaseTests: XCTestCase {
    func testFirstLaunchGoesWelcomeThenLoginThenMain() async {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        XCTAssertEqual(app.flowPhase, .loading)

        await app.connect()
        XCTAssertFalse(app.isConnecting)
        XCTAssertEqual(app.flowPhase, .loading, "Flow advances only when the scene asks")

        app.advanceFlow(completedOnboarding: false, signedIn: false)
        XCTAssertEqual(app.flowPhase, .welcome)

        app.completeWelcome()
        XCTAssertEqual(app.flowPhase, .login)

        app.completeLogin()
        XCTAssertEqual(app.flowPhase, .main)
    }

    func testReturningSignedInUserSkipsToMain() {
        let app = AppState(backend: MockLauncherBackend(), isMock: true)
        app.advanceFlow(completedOnboarding: true, signedIn: true)
        XCTAssertEqual(app.flowPhase, .main)
    }

    func testReturningSignedOutUserGoesToLogin() {
        let app = AppState(backend: MockLauncherBackend(), isMock: true)
        app.advanceFlow(completedOnboarding: true, signedIn: false)
        XCTAssertEqual(app.flowPhase, .login)
    }

    func testAdvanceIsNoOpWhileConnecting() {
        let app = AppState(backend: MockLauncherBackend(), isMock: true)
        app.isConnecting = true
        app.advanceFlow(completedOnboarding: false, signedIn: false)
        XCTAssertEqual(app.flowPhase, .loading)
    }

    func testMockAuthenticateSucceeds() async {
        let app = AppState(backend: MockLauncherBackend(operationDelay: .zero), isMock: true)
        app.flowPhase = .login
        let ok = await app.authenticate(username: "demo_user", password: "x", register: false)
        XCTAssertTrue(ok)
        XCTAssertEqual(app.account.username, "demo_user")
        app.completeLogin()
        XCTAssertEqual(app.flowPhase, .main)
    }
}
