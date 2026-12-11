import AppKit
import ApplicationServices
import XCTest

@testable import StardustMac

/// AX snapshot tests against a *separate* app process: launch the built
/// Stardust binary, walk its accessibility tree by identifier, and press
/// controls with AXPress — exactly what external agents do. Hosting
/// windows in the test process proved unstable, so the app under test
/// runs out-of-process and is always terminated afterwards.
@MainActor
final class AccessibilityTests: XCTestCase {

    // MARK: - AX helpers (foreign process)

    private func attribute(_ element: AXUIElement, _ name: String) -> AnyObject? {
        var value: AnyObject?
        guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
        return value
    }

    private func collect(_ element: AXUIElement, depth: Int, into result: inout Set<String>) {
        guard depth <= 30 else { return }
        if let id = attribute(element, kAXIdentifierAttribute as String) as? String, !id.isEmpty {
            result.insert(id)
        }
        if let kids = attribute(element, kAXChildrenAttribute as String) as? [AXUIElement] {
            for kid in kids { collect(kid, depth: depth + 1, into: &result) }
        }
    }

    private func find(_ element: AXUIElement, id: String, depth: Int) -> AXUIElement? {
        guard depth <= 30 else { return nil }
        if (attribute(element, kAXIdentifierAttribute as String) as? String) == id {
            return element
        }
        if let kids = attribute(element, kAXChildrenAttribute as String) as? [AXUIElement] {
            for kid in kids {
                if let hit = find(kid, id: id, depth: depth + 1) { return hit }
            }
        }
        return nil
    }

    private func identifiers(of pid: pid_t) -> Set<String> {
        var result = Set<String>()
        collect(AXUIElementCreateApplication(pid), depth: 0, into: &result)
        return result
    }

    private func element(of pid: pid_t, identifier: String) -> AXUIElement? {
        find(AXUIElementCreateApplication(pid), id: identifier, depth: 0)
    }

    private func waitForIdentifier(_ id: String, pid: pid_t, timeout: TimeInterval = 20) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if identifiers(of: pid).contains(id) { return true }
            Thread.sleep(forTimeInterval: 0.4)
        }
        return identifiers(of: pid).contains(id)
    }

    /// Sends a Cmd+<digit> route shortcut to the child (no coordinates).
    private func sendRouteShortcut(_ pid: pid_t, virtualKey: CGKeyCode) {
        for keyDown in [true, false] {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: virtualKey, keyDown: keyDown)
            event?.flags = .maskCommand
            event?.postToPid(pid)
        }
        Thread.sleep(forTimeInterval: 0.8)
    }

    /// Presses a sidebar row by identifier: the identifier may sit on the
    /// row's label, so ascend to the row/button ancestor before pressing.
    /// Falls back to the route shortcut; retries because window focus on
    /// this machine is contended.
    /// Brings the child's main window forward (AXMain + Raise) so
    /// selection and shortcuts take effect as they would for a user.
    private func activateChild(_ pid: pid_t) {
        _ = NSRunningApplication(processIdentifier: pid)?
            .activate(options: [.activateAllWindows])
        let appEl = AXUIElementCreateApplication(pid)
        guard let kids = attribute(appEl, kAXChildrenAttribute as String) as? [AXUIElement] else { return }
        for kid in kids where (attribute(kid, kAXRoleAttribute as String) as? String) == "AXWindow" {
            _ = AXUIElementSetAttributeValue(kid, kAXMainAttribute as CFString, kCFBooleanTrue)
            _ = AXUIElementPerformAction(kid, kAXRaiseAction as CFString)
        }
        Thread.sleep(forTimeInterval: 0.5)
    }

    private func navigateByRow(_ pid: pid_t, rowID: String, expectID: String, shortcut: CGKeyCode) -> Bool {
        activateChild(pid)
        for _ in 0..<3 {
            // The identifier sits on the row's label (AXStaticText, whose
            // press is a no-op): ascend to the AXRow and select it —
            // List rows do not support AXPress (-25206), but they do
            // respond to setting AXSelected.
            var node = element(of: pid, identifier: rowID)
            var hops = 0
            while let current = node, hops < 6 {
                let role = attribute(current, kAXRoleAttribute as String) as? String ?? ""
                if role == "AXRow" {
                    _ = AXUIElementSetAttributeValue(current, kAXSelectedAttribute as CFString, kCFBooleanTrue)
                    break
                }
                if ["AXButton", "AXRadioButton", "AXCheckBox"].contains(role) {
                    _ = AXUIElementPerformAction(current, kAXPressAction as CFString)
                    break
                }
                guard let rawParent = attribute(current, kAXParentAttribute as String) else { break }
                // swiftlint:disable:next force_cast
                node = rawParent as! AXUIElement
                hops += 1
            }
            if waitForIdentifier(expectID, pid: pid, timeout: 4) { return true }
            sendRouteShortcut(pid, virtualKey: shortcut)
            if waitForIdentifier(expectID, pid: pid, timeout: 4) { return true }
        }
        return waitForIdentifier(expectID, pid: pid, timeout: 4)
    }

    /// Finds an element by identifier inside the Progress window only
    /// (fast: full-tree walks are slow enough to miss the window).
    private func progressElement(_ pid: pid_t, identifier: String) -> AXUIElement? {
        let appEl = AXUIElementCreateApplication(pid)
        guard let windows = attribute(appEl, kAXWindowsAttribute as String) as? [AXUIElement] else { return nil }
        for window in windows {
            let title = attribute(window, kAXTitleAttribute as String) as? String ?? ""
            if title.localizedCaseInsensitiveContains("Progress"),
               let hit = find(window, id: identifier, depth: 0) {
                return hit
            }
        }
        return nil
    }

    private func waitForProgressElement(_ identifier: String, pid: pid_t, timeout: TimeInterval = 15) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if progressElement(pid, identifier: identifier) != nil { return true }
            Thread.sleep(forTimeInterval: 0.25)
        }
        return progressElement(pid, identifier: identifier) != nil
    }

    /// Finds an element by identifier inside the app window whose
    /// title contains `needle` (subtree walk — full-tree collects miss
    /// secondary windows under load).
    private func windowElement(_ pid: pid_t, titleContains needle: String, identifier: String) -> AXUIElement? {
        let appEl = AXUIElementCreateApplication(pid)
        guard let windows = attribute(appEl, kAXWindowsAttribute as String) as? [AXUIElement] else { return nil }
        for window in windows {
            let title = attribute(window, kAXTitleAttribute as String) as? String ?? ""
            if title.localizedCaseInsensitiveContains(needle),
               let hit = find(window, id: identifier, depth: 0) {
                return hit
            }
        }
        // Fallback: any window (identifiers are app-unique).
        for window in windows {
            if let hit = find(window, id: identifier, depth: 0) {
                return hit
            }
        }
        return nil
    }

    private func waitForWindowElement(_ identifier: String, pid: pid_t, titleContains needle: String, timeout: TimeInterval = 15) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if windowElement(pid, titleContains: needle, identifier: identifier) != nil { return true }
            Thread.sleep(forTimeInterval: 0.25)
        }
        return windowElement(pid, titleContains: needle, identifier: identifier) != nil
    }

    private func pressInWindow(_ pid: pid_t, identifier: String, titleContains needle: String) -> Bool {
        let deadline = Date().addingTimeInterval(15)
        while Date() < deadline {
            if let el = windowElement(pid, titleContains: needle, identifier: identifier),
               AXUIElementPerformAction(el, kAXPressAction as CFString) == .success {
                return true
            }
            Thread.sleep(forTimeInterval: 0.25)
        }
        return false
    }

    /// Presses the first AXButton with the given title in any window
    /// (Settings tab buttons carry titles, not identifiers).
    private func pressButtonTitled(_ pid: pid_t, title: String) -> Bool {
        let deadline = Date().addingTimeInterval(10)
        while Date() < deadline {
            let appEl = AXUIElementCreateApplication(pid)
            guard let windows = attribute(appEl, kAXWindowsAttribute as String) as? [AXUIElement] else { return false }
            for window in windows {
                var hit: AXUIElement?
                func walk(_ el: AXUIElement, _ depth: Int) {
                    guard depth <= 30, hit == nil else { return }
                    let elTitle = attribute(el, kAXTitleAttribute as String) as? String ?? ""
                    let role = attribute(el, kAXRoleAttribute as String) as? String ?? ""
                    if role == "AXButton", elTitle == title { hit = el; return }
                    if let kids = attribute(el, kAXChildrenAttribute as String) as? [AXUIElement] {
                        for kid in kids { walk(kid, depth + 1) }
                    }
                }
                walk(window, 0)
                if let hit, AXUIElementPerformAction(hit, kAXPressAction as CFString) == .success {
                    return true
                }
            }
            Thread.sleep(forTimeInterval: 0.3)
        }
        return false
    }

    private func pressProgress(_ pid: pid_t, identifier: String) -> Bool {
        let appEl = AXUIElementCreateApplication(pid)
        if let windows = attribute(appEl, kAXWindowsAttribute as String) as? [AXUIElement] {
            for window in windows {
                let title = (attribute(window, kAXTitleAttribute as String) as? String) ?? ""
                if title.localizedCaseInsensitiveContains("Progress") {
                    _ = AXUIElementSetAttributeValue(window, kAXMainAttribute as CFString, kCFBooleanTrue)
                    _ = AXUIElementPerformAction(window, kAXRaiseAction as CFString)
                }
            }
        }
        Thread.sleep(forTimeInterval: 0.5)
        let deadline = Date().addingTimeInterval(15)
        while Date() < deadline {
            if let el = progressElement(pid, identifier: identifier),
               AXUIElementPerformAction(el, kAXPressAction as CFString) == .success {
                return true
            }
            Thread.sleep(forTimeInterval: 0.25)
        }
        return false
    }

    /// Collect-walk variant of element lookup returning element refs:
    /// the early-exit find occasionally misses elements the full collect
    /// walk sees (lazy SwiftUI AX materialization under contention).
    private func collectElements(_ pid: pid_t) -> [String: AXUIElement] {
        var result: [String: AXUIElement] = [:]
        func walk(_ element: AXUIElement, _ depth: Int) {
            guard depth <= 30 else { return }
            if let id = attribute(element, kAXIdentifierAttribute as String) as? String, !id.isEmpty {
                result[id] = element
            }
            if let kids = attribute(element, kAXChildrenAttribute as String) as? [AXUIElement] {
                for kid in kids { walk(kid, depth + 1) }
            }
        }
        walk(AXUIElementCreateApplication(pid), 0)
        return result
    }

    private func press(_ pid: pid_t, identifier: String) -> Bool {
        // Retry briefly: elements materialize asynchronously after
        // window/layout changes, so a single lookup can miss. Also
        // re-activate the child: after the progress window closes the
        // main window may not be key, and presses then fail.
        let deadline = Date().addingTimeInterval(15)
        var lastRC: AXError = .success
        var lastRole = "?"
        var attempt = 0
        while Date() < deadline {
            attempt += 1
            if attempt % 3 == 1 { activateChild(pid) }
            let el = element(of: pid, identifier: identifier)
                ?? collectElements(pid)[identifier]
            if let el {
                lastRole = attribute(el, kAXRoleAttribute as String) as? String ?? "?"
                lastRC = AXUIElementPerformAction(el, kAXPressAction as CFString)
                if lastRC == .success { return true }
            }
            Thread.sleep(forTimeInterval: 0.3)
        }
        print("PRESSFAIL \(identifier) role=\(lastRole) rc=\(lastRC.rawValue)")
        return false
    }

    /// The built app binary: explicit override, else the DerivedData
    /// Debug/Release products from the local XcodeGen build.
    private func appBinary() -> String? {
        if let override = ProcessInfo.processInfo.environment["STARDUST_APP_PATH"],
           FileManager.default.isExecutableFile(atPath: override) {
            return override
        }
        let derived = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Developer/Xcode/DerivedData")
        guard let projects = try? FileManager.default.contentsOfDirectory(atPath: derived.path) else { return nil }
        for project in projects where project.hasPrefix("Stardust-") {
            for config in ["Debug", "Release"] {
                let candidate = derived.appendingPathComponent(project)
                    .appendingPathComponent("Build/Products/\(config)/Stardust.app/Contents/MacOS/Stardust")
                if FileManager.default.isExecutableFile(atPath: candidate.path) {
                    return candidate.path
                }
            }
        }
        return nil
    }

    /// UI tests put app windows (demo data, shared defaults) on the
    /// owner's screen, so a plain `swift test` must never start them.
    private func requireUITestOptIn() throws {
        try XCTSkipUnless(
            ProcessInfo.processInfo.environment["STARDUST_UI_TESTS"] == "1",
            "set STARDUST_UI_TESTS=1 to run on-screen UI tests")
    }

    func testAppExposesKeyIdentifiersAndPressableControls() throws {
        try requireUITestOptIn()
        guard let binary = appBinary() else {
            throw XCTSkip("Built Stardust.app not found (set STARDUST_APP_PATH or build Debug first)")
        }
        // Land straight on the main UI in the child.
        let defaults = UserDefaults(suiteName: "com.stardust.launcher")!
        defaults.set(true, forKey: "onboarding.completed")
        defaults.set(true, forKey: "session.signedIn")
        // Deterministic Settings state: About pane selected, Developer
        // mode off (both persist across runs in the shared domain).
        defaults.set("about", forKey: "settings.selectedPane")
        defaults.set(false, forKey: "developer.mode")

        // Launch through LaunchServices (like a user double-click): the
        // window becomes key/frontmost, which direct exec from the test
        // process does not guarantee — and sidebar selection needs it.
        let appPath = URL(filePath: binary)
            .deletingLastPathComponent() // MacOS
            .deletingLastPathComponent() // Contents
            .deletingLastPathComponent() // Stardust.app
            .path
        let opener = Process()
        opener.executableURL = URL(filePath: "/usr/bin/open")
        opener.arguments = ["-n", appPath, "--args", "--mock", "--mock-slow-progress"]
        opener.standardOutput = FileHandle.nullDevice
        opener.standardError = FileHandle.nullDevice
        try opener.run()
        opener.waitUntilExit()
        var pid: pid_t = 0
        for _ in 0..<40 where pid == 0 {
            let finder = Process()
            finder.executableURL = URL(filePath: "/usr/bin/pgrep")
            finder.arguments = ["-f", binary]
            let pipe = Pipe()
            finder.standardOutput = pipe
            try? finder.run()
            finder.waitUntilExit()
            let found = String(data: pipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8)?
                .split(separator: "\n").first
            if let found, let value = Int32(found) { pid = value }
            if pid == 0 { Thread.sleep(forTimeInterval: 0.5) }
        }
        guard pid != 0 else { return XCTFail("app did not launch via open") }
        defer { kill(pid, SIGTERM) }

        // The persisted sign-in flag can race the launch: if the
        // auth gate appears first, sign in through the mock form.
        if waitForIdentifier(AccessibilityID.authUsername, pid: pid, timeout: 8) {
            if let field = element(of: pid, identifier: AccessibilityID.authUsername) {
                _ = AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, "demo_user" as CFString)
            }
            if let field = element(of: pid, identifier: AccessibilityID.authPassword) {
                _ = AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, "demo-pass" as CFString)
            }
            XCTAssertTrue(press(pid, identifier: AccessibilityID.authSubmit), "auth.submit not pressable")
        }

        // Mock launches start behind the demo gate: it must appear
        // before any main UI, and Continue must let the user through.
        guard waitForIdentifier(AccessibilityID.demoGateContinue, pid: pid, timeout: 20) else {
            XCTFail("demoGate.continue never appeared; found: \(identifiers(of: pid).sorted())")
            return
        }
        let gateIDs = identifiers(of: pid)
        XCTAssertTrue(gateIDs.contains(AccessibilityID.demoGateTitle), "demoGate.title missing")
        XCTAssertTrue(gateIDs.contains(AccessibilityID.demoGateBody), "demoGate.body missing")
        XCTAssertTrue(gateIDs.contains(AccessibilityID.demoGateQuit), "demoGate.quit missing")
        XCTAssertTrue(press(pid, identifier: AccessibilityID.demoGateContinue), "demoGate.continue not pressable")

        guard waitForIdentifier(AccessibilityID.homeInstall, pid: pid) else {
            XCTFail("home.install never appeared; found: \(identifiers(of: pid).sorted())")
            return
        }
        let homeIDs = identifiers(of: pid)
        for required in [
            AccessibilityID.accountRow,
            AccessibilityID.settingsGear,
            AccessibilityID.toolbarMore,
            AccessibilityID.sidebarRow("home"),
            AccessibilityID.sidebarRow("build"),
            AccessibilityID.sidebarRow("logs"),
            AccessibilityID.sidebarRow("map"),
        ] {
            XCTAssertTrue(homeIDs.contains(required), "missing \(required) on Home; found: \(homeIDs.sorted())")
        }

        // Logs via the sidebar row (AXPress) or its shortcut — no coordinates.
        XCTAssertTrue(
            navigateByRow(pid, rowID: AccessibilityID.sidebarRow("logs"), expectID: AccessibilityID.logsRegex, shortcut: 23),
            "logs.regex missing after navigation")
        XCTAssertTrue(identifiers(of: pid).contains(AccessibilityID.logsFollow), "logs.follow missing")

        // Build: open folder + profile picker present; mod toggle flips.
        XCTAssertTrue(
            navigateByRow(pid, rowID: AccessibilityID.sidebarRow("build"), expectID: AccessibilityID.buildOpenFolder, shortcut: 19),
            "build.openFolder missing after navigation")
        XCTAssertTrue(waitForIdentifier(AccessibilityID.buildOpenFolder, pid: pid), "build.openFolder missing")
        let buildIDs = identifiers(of: pid)
        XCTAssertTrue(buildIDs.contains(AccessibilityID.buildProfilePicker), "build.profilePicker missing; found: \(buildIDs.sorted())")
        let toggleID = AccessibilityID.buildModToggle("Voxy")
        XCTAssertTrue(waitForIdentifier(toggleID, pid: pid, timeout: 10), "build.modToggle.voxy missing")
        guard let toggle = element(of: pid, identifier: toggleID) else {
            return XCTFail("mod toggle element vanished")
        }
        let before = (attribute(toggle, kAXValueAttribute as String) as? NSNumber)?.intValue
        XCTAssertEqual(AXUIElementPerformAction(toggle, kAXPressAction as CFString), .success)
        Thread.sleep(forTimeInterval: 0.6)
        let after = element(of: pid, identifier: toggleID)
            .flatMap { attribute($0, kAXValueAttribute as String) as? NSNumber }?.intValue
        XCTAssertNotEqual(before, after, "AXPress on the mod toggle must flip its value")

        // Achievements (mock demo, full 1205 dataset): the tab exists,
        // hidden-but-unstarted rows are filtered out, and tapping a row
        // opens the detail sheet with its rewards.
        XCTAssertTrue(
            identifiers(of: pid).contains(AccessibilityID.achievementsTab),
            "achievements.tab missing in mock")
        XCTAssertTrue(
            navigateByRow(
                pid, rowID: AccessibilityID.achievementsTab,
                expectID: AccessibilityID.achievementsRow("blazeandcave:adventure/a_chiptune_relic"), shortcut: 18),
            "achievements first row missing after navigation")
        let achIDs = identifiers(of: pid)
        XCTAssertTrue(achIDs.contains(AccessibilityID.achievementsSort), "achievements.sort missing")
        for required in [
            AccessibilityID.achievementsRow("blazeandcave:adventure/all_chained_up"),
            AccessibilityID.achievementsLockedChip("blazeandcave:adventure/all_around_the_world"),
        ] {
            XCTAssertTrue(achIDs.contains(required), "missing \(required); found: \(achIDs.sorted())")
        }
        XCTAssertFalse(
            achIDs.contains(AccessibilityID.achievementsRow("blazeandcave:adventure/awards_ceremony")),
            "hidden unstarted row must not render")
        XCTAssertTrue(
            press(pid, identifier: AccessibilityID.achievementsRow("blazeandcave:adventure/all_around_the_world")),
            "achievements row not pressable")
        XCTAssertTrue(
            waitForIdentifier(AccessibilityID.achievementsDetailTitle, pid: pid, timeout: 15),
            "achievements detail did not open; found: \(identifiers(of: pid).sorted())")
        let detailIDs = identifiers(of: pid)
        for required in [
            AccessibilityID.achievementsDetailTier,
            AccessibilityID.achievementsDetailReward("clock"),
            AccessibilityID.achievementsDetailReward("minecraft:emerald"),
        ] {
            XCTAssertTrue(detailIDs.contains(required), "missing \(required) in detail")
        }
        XCTAssertTrue(
            press(pid, identifier: AccessibilityID.achievementsDetailClose),
            "achievements.detail.close not pressable")
        Thread.sleep(forTimeInterval: 0.8)
        XCTAssertFalse(
            identifiers(of: pid).contains(AccessibilityID.achievementsDetailTitle),
            "achievements detail must close")

        // Account page: sidebar row highlights (selected), Sign out
        // returns to the auth gate, Telegram sign-in by username
        // (mock) lands back on the main UI.
        XCTAssertTrue(press(pid, identifier: AccessibilityID.accountRow), "account.row not pressable")
        XCTAssertTrue(
            waitForIdentifier(AccessibilityID.accountWardrobe, pid: pid, timeout: 10),
            "account page missing")
        if let row = element(of: pid, identifier: AccessibilityID.accountRow) {
            let selected = (attribute(row, kAXSelectedAttribute as String) as? NSNumber)?.boolValue ?? false
            XCTAssertTrue(selected, "account row must be selected on the account page")
        }
        XCTAssertTrue(press(pid, identifier: AccessibilityID.accountSignOut), "account.signOut not pressable")
        guard waitForIdentifier(AccessibilityID.authUsername, pid: pid, timeout: 15) else {
            return XCTFail("auth.username missing after sign out; found: \(identifiers(of: pid).sorted())")
        }
        if let field = element(of: pid, identifier: AccessibilityID.authUsername) {
            XCTAssertEqual(
                AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, "launcher_test_1" as CFString),
                .success, "setting telegram username failed")
        }
        XCTAssertTrue(press(pid, identifier: AccessibilityID.authTelegramSubmit), "auth.telegramSubmit not pressable")
        XCTAssertTrue(
            waitForIdentifier(AccessibilityID.homeInstall, pid: pid, timeout: 20),
            "telegram sign-in did not reach the main UI")

        // Progress window (mock): Install opens it, Close hides without
        // cancelling, and the install runs to success on its own
        // (Home ends up showing Play, window closed by then).
        XCTAssertTrue(
            navigateByRow(pid, rowID: AccessibilityID.sidebarRow("home"), expectID: AccessibilityID.homeInstall, shortcut: 18),
            "home.install missing after returning Home")
        XCTAssertTrue(press(pid, identifier: AccessibilityID.homeInstall), "home.install not pressable")
        XCTAssertTrue(
            waitForProgressElement(AccessibilityID.progressCancel, pid: pid, timeout: 15),
            "progress window did not appear after Install")
        let requiredProgress = [
            AccessibilityID.progressTitle,
            AccessibilityID.progressStage,
            AccessibilityID.progressBar,
            AccessibilityID.progressClose,
        ]
        var foundProgress = Set<String>()
        let progressDeadline = Date().addingTimeInterval(20)
        while Date() < progressDeadline, foundProgress.count < requiredProgress.count {
            for required in requiredProgress where !foundProgress.contains(required) {
                if progressElement(pid, identifier: required) != nil {
                    foundProgress.insert(required)
                }
            }
            if foundProgress.count < requiredProgress.count {
                Thread.sleep(forTimeInterval: 0.3)
            }
        }
        for required in requiredProgress {
            XCTAssertTrue(foundProgress.contains(required), "missing \(required) in progress window")
        }
        XCTAssertTrue(pressProgress(pid, identifier: AccessibilityID.progressClose), "progress.close not pressable")
        XCTAssertTrue(
            waitForIdentifier(AccessibilityID.homePlay, pid: pid, timeout: 40),
            "install did not complete after Close (Close must not cancel)")
        Thread.sleep(forTimeInterval: 0.8)
        XCTAssertFalse(
            identifiers(of: pid).contains(AccessibilityID.progressCancel),
            "progress window must be closed after completion")
        // Settings (last: opens a second window). The version is always
        // visible; the developer dump appears only with Developer mode on.
        XCTAssertTrue(
            navigateByRow(pid, rowID: AccessibilityID.sidebarRow("home"), expectID: AccessibilityID.homePlay, shortcut: 18),
            "home.play missing before Settings")
        XCTAssertTrue(press(pid, identifier: AccessibilityID.settingsGear), "settingsGear not pressable")
        XCTAssertTrue(pressButtonTitled(pid, title: "About"), "About tab button not pressable")
        XCTAssertTrue(
            waitForWindowElement(AccessibilityID.settingsVersion, pid: pid, titleContains: "Settings", timeout: 15),
            "settings.version missing (must be always visible)")
        XCTAssertTrue(
            waitForWindowElement(AccessibilityID.settingsDeveloperToggle, pid: pid, titleContains: "Settings", timeout: 10),
            "settings.developerToggle missing")
        Thread.sleep(forTimeInterval: 0.5)
        // Developer mode persists across runs: normalize to OFF first
        // (the pre-launch defaults write can race cfprefsd flushing).
        func developerToggleOn() -> Bool {
            guard let toggle = windowElement(pid, titleContains: "Settings", identifier: AccessibilityID.settingsDeveloperToggle) else { return false }
            return (attribute(toggle, kAXValueAttribute as String) as? NSNumber)?.intValue == 1
        }
        if developerToggleOn() {
            XCTAssertTrue(
                pressInWindow(pid, identifier: AccessibilityID.settingsDeveloperToggle, titleContains: "Settings"),
                "settings.developerToggle not pressable (turning off)")
            let offDeadline = Date().addingTimeInterval(5)
            while Date() < offDeadline,
                  windowElement(pid, titleContains: "Settings", identifier: AccessibilityID.settingsDevText) != nil {
                Thread.sleep(forTimeInterval: 0.25)
            }
        }
        XCTAssertNil(
            windowElement(pid, titleContains: "Settings", identifier: AccessibilityID.settingsDevText),
            "settings.devText must be absent while Developer mode is off")
        XCTAssertTrue(
            pressInWindow(pid, identifier: AccessibilityID.settingsDeveloperToggle, titleContains: "Settings"),
            "settings.developerToggle not pressable")
        XCTAssertTrue(
            waitForWindowElement(AccessibilityID.settingsDevText, pid: pid, titleContains: "Settings", timeout: 10),
            "settings.devText missing after enabling Developer mode")
        if let devText = windowElement(pid, titleContains: "Settings", identifier: AccessibilityID.settingsDevText) {
            let value = (attribute(devText, kAXValueAttribute as String) as? String)
                ?? (attribute(devText, kAXTitleAttribute as String) as? String) ?? ""
            XCTAssertTrue(value.contains("demo_mode"), "dev dump must contain demo_mode; got: \(value.prefix(200))")
            XCTAssertTrue(value.contains("app.version"), "dev dump must contain app.version; got: \(value.prefix(200))")
        }
        XCTAssertNotNil(
            windowElement(pid, titleContains: "Settings", identifier: AccessibilityID.settingsDevCopy),
            "settings.devCopy missing")

    }

    /// Core-down flow (live launch against a dead port): full-window
    /// splash without the sidebar; the debug-log button opens
    /// full-screen Logs (still no sidebar) with Back returning to
    /// the splash.
    func testCoreDownSplashAndFullscreenLogs() throws {
        try requireUITestOptIn()
        guard let binary = appBinary() else {
            throw XCTSkip("Built Stardust.app not found (set STARDUST_APP_PATH or build Debug first)")
        }
        let defaults = UserDefaults(suiteName: "com.stardust.launcher")!
        defaults.set(true, forKey: "onboarding.completed")
        defaults.set(true, forKey: "session.signedIn")
        defaults.set("about", forKey: "settings.selectedPane")
        defaults.set(false, forKey: "developer.mode")

        let appPath = URL(filePath: binary)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .path
        let opener = Process()
        opener.executableURL = URL(filePath: "/usr/bin/open")
        opener.arguments = ["-n", appPath, "--env", "STARDUST_CORE_PORT=47699"]
        opener.standardOutput = FileHandle.nullDevice
        opener.standardError = FileHandle.nullDevice
        try opener.run()
        opener.waitUntilExit()
        var pid: pid_t = 0
        for _ in 0..<40 where pid == 0 {
            let finder = Process()
            finder.executableURL = URL(filePath: "/usr/bin/pgrep")
            finder.arguments = ["-f", binary]
            let pipe = Pipe()
            finder.standardOutput = pipe
            try? finder.run()
            finder.waitUntilExit()
            let found = String(data: pipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8)?
                .split(separator: "\n").first
            if let found, let value = Int32(found) { pid = value }
            if pid == 0 { Thread.sleep(forTimeInterval: 0.5) }
        }
        guard pid != 0 else { return XCTFail("app did not launch via open") }
        defer { kill(pid, SIGTERM) }

        // Supervisor exhausts its probes, then the splash settles:
        // Try again present, sidebar entirely absent.
        guard waitForIdentifier(AccessibilityID.coreDownRetry, pid: pid, timeout: 40) else {
            return XCTFail("coreDown.retry never appeared; found: \(identifiers(of: pid).sorted())")
        }
        let splashIDs = identifiers(of: pid)
        XCTAssertTrue(splashIDs.contains(AccessibilityID.coreDownTitle), "coreDown.title missing")
        XCTAssertFalse(
            splashIDs.contains(AccessibilityID.sidebarRow("home")),
            "sidebar must be hidden while the core is down")

        // Debug log: full-screen Logs, still no sidebar, Back present.
        XCTAssertTrue(press(pid, identifier: AccessibilityID.coreDownDebugLog), "coreDown.debugLog not pressable")
        guard waitForIdentifier(AccessibilityID.logsBack, pid: pid, timeout: 15) else {
            return XCTFail("logs.back never appeared; found: \(identifiers(of: pid).sorted())")
        }
        let logIDs = identifiers(of: pid)
        XCTAssertFalse(
            logIDs.contains(AccessibilityID.sidebarRow("home")),
            "sidebar must stay hidden in core-down fullscreen logs")
        XCTAssertTrue(logIDs.contains(AccessibilityID.logsSourceFilter), "logs.sourceFilter missing")

        // Notifications bell opens the panel popover (empty here:
        // a dead core spawns nothing and offers no force reload).
        XCTAssertTrue(press(pid, identifier: AccessibilityID.notificationsBell), "notifications.bell not pressable")
        XCTAssertTrue(
            waitForIdentifier(AccessibilityID.notificationsPanel, pid: pid, timeout: 10),
            "notifications.panel missing after bell press")
        XCTAssertTrue(
            press(pid, identifier: AccessibilityID.notificationsClose),
            "notifications.close not pressable")
        // After closing, the bell must not stay selected/highlighted.
        if let bell = element(of: pid, identifier: AccessibilityID.notificationsBell) {
            let selected = (attribute(bell, kAXSelectedAttribute as String) as? NSNumber)?.boolValue ?? false
            XCTAssertFalse(selected, "bell must not be selected after the panel closes")
        }

        // Back returns to the splash (core still down).
        XCTAssertTrue(press(pid, identifier: AccessibilityID.logsBack), "logs.back not pressable")
        XCTAssertTrue(
            waitForIdentifier(AccessibilityID.coreDownRetry, pid: pid, timeout: 15),
            "coreDown.retry missing after Back from logs")
    }
}
