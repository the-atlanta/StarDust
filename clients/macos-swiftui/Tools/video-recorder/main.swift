import AppKit

// First-launch videos on the REAL backend, driven through the AX tree.
// Usage: recorder <Stardust.app> <stardust-core> <work-dir> <out-dir>
// Runs its own core (fresh data dir, own port) and its own app instance,
// so the owner's session and running processes are never touched.
// Every run registers a new throwaway account.

let arguments = CommandLine.arguments
guard arguments.count == 5 else {
    print("usage: recorder <Stardust.app> <stardust-core> <work-dir> <out-dir>")
    exit(2)
}
_ = NSApplication.shared
let (appPath, corePath, workDir, outDir) = (arguments[1], arguments[2], arguments[3], arguments[4])
let port = "47931"
let stamp = { let f = DateFormatter(); f.dateFormat = "ddHHmmss"; return f.string(from: Date()) }()
let username = "lt_\(stamp)"
let password = "T" + UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(15)

func spawn(_ path: String, _ args: [String], _ env: [String: String], log: String) throws -> Process {
    let process = Process()
    process.executableURL = URL(filePath: path)
    process.arguments = args
    process.environment = ProcessInfo.processInfo.environment.merging(env) { $1 }
    FileManager.default.createFile(atPath: log, contents: nil)
    process.standardOutput = FileHandle(forWritingAtPath: log)
    process.standardError = process.standardOutput
    try process.run()
    return process
}

func note(_ step: String) {
    print("\(Date().formatted(date: .omitted, time: .standard)) \(step)")
    fflush(stdout)
}

func pause(_ seconds: Double) { Thread.sleep(forTimeInterval: seconds) }

try FileManager.default.createDirectory(atPath: outDir, withIntermediateDirectories: true)
try FileManager.default.createDirectory(atPath: workDir + "/data-\(stamp)", withIntermediateDirectories: true)
let core = try spawn(corePath, [], [
    "STARDUST_DATA_DIR": workDir + "/data-\(stamp)",
    "STARDUST_SERVER_URL": "https://admin.zeragorn.xyz",
    "STARDUST_GRPC_ADDR": "127.0.0.1:\(port)",
], log: workDir + "/core.log")
pause(2)
let app = try spawn(appPath + "/Contents/MacOS/Stardust",
    ["-onboarding.completed", "NO", "-session.signedIn", "NO"],
    ["STARDUST_CORE_PORT": port], log: workDir + "/app.log")
let ui = AXDriver(pid: app.processIdentifier)
let capture = Capture()
let watcherLock = WatcherLock()
var failed = false

func bringForward() {
    NSRunningApplication(processIdentifier: ui.pid)?.activate(options: [.activateAllWindows])
    AXUIElementSetAttributeValue(ui.root, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
    pause(1.5)
}

/// Runs an async call from the scenario thread.
func blocking(_ work: @escaping @Sendable () async throws -> Void) throws {
    let done = DispatchSemaphore(value: 0)
    nonisolated(unsafe) var failure: (any Error)?
    Task.detached {
        do { try await work() } catch { failure = error }
        done.signal()
    }
    done.wait()
    if let failure { throw failure }
}

@Sendable func showApp() throws {
    // Stage Manager animates the switch: do not film it.
    capture.hide()
    bringForward()
    // Margin for the popover, which may overhang the window edge.
    try blocking { try await capture.show(pid: ui.pid, crop: { $0.insetBy(dx: -70, dy: 0) }) }
}

/// Films only the bot's chat pane; frames are dropped if the chat changes.
@Sendable func showBot(_ bot: Telegram, start: String?) throws {
    capture.hide()
    try bot.open(start: start)
    guard let paneX = bot.paneMinX else { throw Failure("no chat pane") }
    try blocking {
        try await capture.show(
            pid: bot.pid,
            crop: { CGRect(x: paneX, y: $0.minY, width: $0.maxX - paneX, height: $0.height) },
            allowed: { bot.isBotOpen })
    }
}

func record(_ name: String, _ scenario: @escaping @Sendable () throws -> Void) async throws {
    let take = URL(filePath: "\(workDir)/\(name).mov")
    try showApp()
    try capture.start(to: take)
    note("recording \(name)")
    pause(1)
    // Off the main thread: the scenario blocks while it waits.
    do { try await Task.detached { try scenario() }.value } catch {
        try await capture.stop()
        throw error
    }
    pause(2.5)
    try await capture.stop()
    let saved = URL(filePath: "\(outDir)/\(name).mov")
    try? FileManager.default.removeItem(at: saved)
    try FileManager.default.moveItem(at: take, to: saved)
    note("saved \(name)")
}

do {
    try ui.element("auth.username", timeout: 5)
    throw Failure("expected the welcome screen first")
} catch let error as Failure where error.description.hasPrefix("timed out") {}

do {
    note("account \(username)")
    try await record("1-register-install") {
        try ui.wait("welcome") { ui.first(in: ui.root) { ui.text($0) == "Continue" } }
        pause(1.5)
        let button = try ui.wait("Continue") {
            ui.first(in: ui.root) { ui.attr($0, kAXRoleAttribute) as? String == kAXButtonRole && ui.text($0).contains("Continue") }
        }
        AXUIElementPerformAction(button, kAXPressAction as CFString)
        try ui.press("auth.toggleMode", child: "Create account")
        pause(1)
        try ui.type(username, into: "auth.username")
        try ui.type(password, into: "auth.password")
        pause(1)
        try ui.press("auth.submit")
        note("submitted registration")
        try ui.element("home.install", timeout: 90)
        pause(2.5)
        try ui.press("home.install")
        note("install started")
        try ui.element("home.play", timeout: 420)
        note("installed")
        pause(3.5) // toast slides into the inbox
        try ui.press("notifications.bell")
        note("notifications popover")
        pause(3)
        try ui.press("notifications.bell")
    }
    try await record("2-password-login") {
        try ui.press("account.row")
        pause(1.5)
        try ui.press("account.signOut")
        try ui.element("auth.submit")
        pause(1.5)
        try ui.type(username, into: "auth.username")
        try ui.type(password, into: "auth.password")
        pause(1)
        try ui.press("auth.submit")
        try ui.element("account.signOut", timeout: 90)
        note("signed in with password")
        pause(3)
    }
    let telegram = TelegramScenario(
        ui: ui, username: "tg_\(stamp)", password: String(password),
        botName: "aoba_lol_bot", botTitle: "aoba.lol", showApp: showApp, showBot: showBot)
    try await record("3-telegram") { try telegram.run() }
} catch {
    note("FAILED: \(error)")
    failed = true
}
watcherLock.release()
app.terminate()
core.terminate()
exit(failed ? 1 : 0)
