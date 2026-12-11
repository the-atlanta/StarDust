import XCTest

@testable import StardustMac

/// Guards the small-screen window clamping (1280×720 and 1024×600 laptops).
final class WindowFitTests: XCTestCase {
    private let ideal = CGRect(x: 460, y: 175, width: 1000, height: 700)

    func testIdealWindowFits1280x720VisibleFrame() {
        // 1280×720 points minus menu bar/dock: assume 1280×678 visible.
        let visible = CGRect(x: 0, y: 0, width: 1280, height: 678)
        let fitted = WindowFitView.clampedFrame(windowFrame: ideal, visibleFrame: visible)
        XCTAssertEqual(fitted.width, 1000)
        XCTAssertEqual(fitted.height, 678)
        XCTAssertEqual(fitted.midX, visible.midX)
        XCTAssertEqual(fitted.midY, visible.midY)
    }

    func testIdealWindowShrinksInside1024x600VisibleFrame() {
        let visible = CGRect(x: 0, y: 25, width: 1024, height: 575)
        let fitted = WindowFitView.clampedFrame(windowFrame: ideal, visibleFrame: visible)
        XCTAssertEqual(fitted.width, 1000)
        XCTAssertEqual(fitted.height, 575)
        XCTAssertTrue(visible.contains(fitted))
    }

    func testSmallWindowIsOnlyCentered() {
        let visible = CGRect(x: 0, y: 0, width: 1920, height: 1050)
        let small = CGRect(x: 0, y: 0, width: 800, height: 600)
        let fitted = WindowFitView.clampedFrame(windowFrame: small, visibleFrame: visible)
        XCTAssertEqual(fitted.size, small.size)
        XCTAssertEqual(fitted.midX, visible.midX)
        XCTAssertEqual(fitted.midY, visible.midY)
    }
}
