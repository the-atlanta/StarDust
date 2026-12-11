import XCTest

/// Smoke tests for the main window.
///
/// They run the app with the mock backend and force English so assertions do
/// not depend on the language of the machine.
final class StardustMacUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    @MainActor
    func testLaunchesAndNavigatesToLogs() throws {
        let app = XCUIApplication()
        app.launchArguments += ["--mock", "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()

        XCTAssertTrue(app.windows.firstMatch.waitForExistence(timeout: 15), "The main window did not appear")

        let logsRow = app.staticTexts["Logs"].firstMatch
        XCTAssertTrue(logsRow.waitForExistence(timeout: 10), "The sidebar did not show the Logs row")
        logsRow.click()

        XCTAssertTrue(app.searchFields["Search logs"].waitForExistence(timeout: 10), "The log search field did not appear")
    }
}
