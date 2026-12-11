import XCTest

@testable import StardustMac

final class ProgressEstimateTests: XCTestCase {
    func testHiddenUntilSettledThenDamped() {
        let start = Date(timeIntervalSince1970: 0)
        var estimate = ProgressEstimate()
        estimate.add(etaSecs: 40, at: start)
        XCTAssertNil(estimate.seconds(at: start.addingTimeInterval(2)))
        estimate.add(etaSecs: 400, at: start.addingTimeInterval(6))
        XCTAssertEqual(estimate.seconds(at: start.addingTimeInterval(6)), 60)
        estimate.add(etaSecs: nil, at: start.addingTimeInterval(7))
        XCTAssertNil(estimate.seconds(at: start.addingTimeInterval(20)))
    }
}
