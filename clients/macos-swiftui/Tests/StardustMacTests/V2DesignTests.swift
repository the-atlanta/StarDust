import StardustClient
import XCTest

@testable import StardustMac

/// Tests for the v2 design pieces: library filtering, regex-variant
/// parsing and the log line-index mapping.
final class V2DesignTests: XCTestCase {
    private func build(_ name: String, installed: Bool) -> LauncherBuild {
        .init(name: name, version: "1", minecraft: "1.21.1", loader: "neoforge", installed: installed)
    }

    func testLibraryFilterByInstalledAndSearch() {
        let entries = [build("Alpha", installed: true), build("Beta", installed: false), build("alphabet", installed: true)]
        XCTAssertEqual(LibraryView.filtered(entries: entries, search: "", onlyInstalled: false, sortByName: false).count, 3)
        XCTAssertEqual(LibraryView.filtered(entries: entries, search: "", onlyInstalled: true, sortByName: false).map(\.name), ["Alpha", "alphabet"])
        XCTAssertEqual(LibraryView.filtered(entries: entries, search: "ALPH", onlyInstalled: false, sortByName: false).count, 2)
        XCTAssertEqual(LibraryView.filtered(entries: entries, search: "zzz", onlyInstalled: false, sortByName: false).count, 0)
    }

    func testLibrarySortByNameIsCaseInsensitive() {
        let entries = [build("bravo", installed: true), build("Alpha", installed: true), build("charlie", installed: true)]
        XCTAssertEqual(
            LibraryView.filtered(entries: entries, search: "", onlyInstalled: false, sortByName: true).map(\.name),
            ["Alpha", "bravo", "charlie"]
        )
    }

    func testRegexVariantParsing() {
        let fromArg = AppEnvironment(arguments: ["Stardust", "--regex-variant=3"], environment: [:])
        XCTAssertEqual(fromArg.regexVariant, 3)
        let fromEnv = AppEnvironment(arguments: ["Stardust"], environment: ["STARDUST_REGEX_VARIANT": "5"])
        XCTAssertEqual(fromEnv.regexVariant, 5)
        let clamped = AppEnvironment(arguments: ["Stardust"], environment: ["STARDUST_REGEX_VARIANT": "9"])
        XCTAssertEqual(clamped.regexVariant, 3, "Invalid values fall back to the chip design (3)")
        let home21 = AppEnvironment(arguments: ["Stardust", "--home-variant=21"], environment: [:])
        XCTAssertEqual(home21.homeVariant, 21)
    }

    func testLogLineIndexMapping() {
        let offsets = [0, 10, 25, 30]
        XCTAssertEqual(LogTextView.entryIndex(atCharacterIndex: 0, offsets: offsets), 0)
        XCTAssertEqual(LogTextView.entryIndex(atCharacterIndex: 9, offsets: offsets), 0)
        XCTAssertEqual(LogTextView.entryIndex(atCharacterIndex: 10, offsets: offsets), 1)
        XCTAssertEqual(LogTextView.entryIndex(atCharacterIndex: 24, offsets: offsets), 1)
        XCTAssertEqual(LogTextView.entryIndex(atCharacterIndex: 100, offsets: offsets), 3)
        XCTAssertNil(LogTextView.entryIndex(atCharacterIndex: 0, offsets: []))
        XCTAssertNil(LogTextView.entryIndex(atCharacterIndex: -1, offsets: offsets))
    }
}

extension V2DesignTests {
    func testHomeListLayoutFitsAllAtFullHeight() {
        // 1000x700 window: ~338pt of list height in a stretched card.
        XCTAssertEqual(HomeListLayout.visibleCount(availableHeight: 338, rowPitch: 28, total: 8), 8)
        XCTAssertEqual(HomeListLayout.visibleCount(availableHeight: 338, rowPitch: 24, total: 10), 10)
    }

    func testHomeListLayoutTruncatesAtSmallHeight() {
        XCTAssertEqual(HomeListLayout.visibleCount(availableHeight: 90, rowPitch: 28, total: 8), 2)
        XCTAssertEqual(HomeListLayout.visibleCount(availableHeight: 90, rowPitch: 24, total: 10), 3)
        XCTAssertEqual(HomeListLayout.visibleCount(availableHeight: 10, rowPitch: 28, total: 8), 0)
        XCTAssertEqual(HomeListLayout.visibleCount(availableHeight: 338, rowPitch: 28, total: 0), 0)
    }

    func testHomeListLayoutFixedPoint() {
        // A card hugging to listHeight(fit) must re-measure to the same fit.
        for total in [8, 10] {
            for pitch: CGFloat in [24, 28] {
                for fit in 0...total {
                    let height = HomeListLayout.listHeight(fit: fit, total: total, rowPitch: pitch)
                    XCTAssertEqual(
                        HomeListLayout.visibleCount(
                            availableHeight: height, rowPitch: pitch, total: total),
                        fit, "fit \(fit) of \(total) at pitch \(pitch) must be stable")
                }
            }
        }
    }
}
