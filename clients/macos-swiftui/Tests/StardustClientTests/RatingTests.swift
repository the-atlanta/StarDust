import XCTest
@testable import StardustClient

final class RatingTests: XCTestCase {
    func testWireBoardsMapAndFormat() {
        var entry = Stardust_Core_V1_LeaderboardEntry()
        entry.rank = 1
        entry.username = "nikki"
        entry.value = 127_914
        var dto = Stardust_Core_V1_Leaderboards()
        dto.playtime = [entry]
        let rating = GRPCLauncherBackend.mapRating(dto)
        XCTAssertEqual(rating.boards[.playtime]?.first?.username, "nikki")
        XCTAssertEqual(rating.boards[.deaths], [])
        XCTAssertTrue(ServerRating.format(127_914, on: .playtime).hasPrefix("35"))
    }
}
