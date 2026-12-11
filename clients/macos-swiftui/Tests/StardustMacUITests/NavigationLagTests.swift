import XCTest

/// Measures how long a route switch takes to show the destination's first
/// meaningful element, median of three attempts per transition.
///
/// This is a regression guard against "laggy page switching": views being
/// recreated from scratch (losing state and reloading) on every visit.
final class NavigationLagTests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    @MainActor
    func testRouteSwitchLatency() throws {
        let app = XCUIApplication()
        app.launchArguments += ["--mock", "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()

        var results: [String] = []
        let homeMarker = app.buttons["Install"]
        XCTAssertTrue(homeMarker.waitForExistence(timeout: 15), "Home did not appear")

        func measure(_ name: String, shortcut: String?, marker: XCUIElement) -> TimeInterval {
            var samples: [TimeInterval] = []
            for _ in 0..<3 {
                let start = Date()
                if let shortcut {
                    app.typeKey(shortcut, modifierFlags: [.command])
                }
                XCTAssertTrue(marker.waitForExistence(timeout: 10), "\(name): destination never appeared")
                samples.append(Date().timeIntervalSince(start))
                // Return to Home between samples so each attempt starts alike.
                app.typeKey("1", modifierFlags: [.command])
                XCTAssertTrue(homeMarker.waitForExistence(timeout: 10), "\(name): returning Home failed")
            }
            let sorted = samples.sorted()
            let median = sorted[1]
            let line = "LAG \(name): median=\(String(format: "%.3f", median))s (\(samples.map { String(format: "%.3f", $0) }.joined(separator: ", ")))"
            print(line)
            results.append(line)
            return median
        }

        let build = measure("Home->Build", shortcut: "2", marker: app.radioButtons["Mods"])
        let logs = measure("Home->Logs", shortcut: "5", marker: app.searchFields["Search logs"])
        let server = measure("Home->Server", shortcut: "3", marker: app.buttons["Copy Address"])
        let news = measure("Home->News", shortcut: "4", marker: app.buttons["Mark All As Read"])

        // Settings is a separate window opened with Cmd+,.
        var settingsMedian: TimeInterval = 0
        var settingsSamples: [TimeInterval] = []
        for _ in 0..<3 {
            let start = Date()
            app.typeKey(",", modifierFlags: [.command])
            XCTAssertTrue(app.staticTexts["Version"].waitForExistence(timeout: 10), "Settings did not appear")
            settingsSamples.append(Date().timeIntervalSince(start))
            app.typeKey("w", modifierFlags: [.command])
            app.typeKey("1", modifierFlags: [.command])
            XCTAssertTrue(homeMarker.waitForExistence(timeout: 10), "Returning Home failed")
        }
        settingsMedian = settingsSamples.sorted()[1]
        let settingsLine = "LAG Home->Settings: median=\(String(format: "%.3f", settingsMedian))s (\(settingsSamples.map { String(format: "%.3f", $0) }.joined(separator: ", ")))"
        print(settingsLine)
        results.append(settingsLine)

        let attachment = XCTAttachment(string: results.joined(separator: "\n"))
        attachment.name = "lag-results"
        attachment.lifetime = .keepAlways
        add(attachment)

        // Generous ceiling: this guards against multi-second stalls and
        // beachballs, not against normal frame-level variance on a loaded CI host.
        for (name, median) in [("Build", build), ("Logs", logs), ("Server", server), ("News", news), ("Settings", settingsMedian)] {
            XCTAssertLessThan(median, 2.0, "\(name) switch took \(median)s")
        }
    }
}
