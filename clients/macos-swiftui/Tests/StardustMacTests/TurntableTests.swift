import XCTest

@testable import StardustMac

@MainActor
final class TurntableTests: XCTestCase {
    func testNearestLoadedFrameWrapsAroundTheCircle() {
        var loaded = Array(repeating: false, count: 96)
        loaded[0] = true
        loaded[48] = true
        XCTAssertEqual(Turntable.nearest(to: 359, loaded: loaded), 0)
        XCTAssertEqual(Turntable.nearest(to: -10, loaded: loaded), 0)
        XCTAssertEqual(Turntable.nearest(to: 190, loaded: loaded), 48)
        XCTAssertEqual(Turntable.nearest(to: 720 + 180, loaded: loaded), 48)
    }
}
