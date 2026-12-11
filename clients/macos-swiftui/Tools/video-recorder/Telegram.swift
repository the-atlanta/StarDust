import AppKit
import ApplicationServices

/// Drives exactly one chat in Telegram for macOS: the server's bot. Everything
/// is checked against the chat header, so no other chat is touched or filmed.
/// Telegram exposes neither the Start button nor inline buttons as pressable
/// elements, so those two are clicked at positions taken from the AX tree.
struct Telegram: Sendable {
    let pid: pid_t
    let bot: String
    let title: String
    var ui: AXDriver { AXDriver(pid: pid) }

    init(bot: String, title: String) throws {
        guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: "ru.keepcoder.Telegram").first
        else { throw Failure("Telegram is not running") }
        pid = app.processIdentifier
        self.bot = bot
        self.title = title
    }

    private var window: AXUIElement? { (ui.attr(ui.root, kAXWindowsAttribute) as? [AXUIElement])?.first }

    private func role(_ el: AXUIElement) -> String { ui.attr(el, kAXRoleAttribute) as? String ?? "" }

    func frame(_ el: AXUIElement) -> CGRect {
        var point = CGPoint.zero, size = CGSize.zero
        if let v = ui.attr(el, kAXPositionAttribute) { AXValueGetValue(v as! AXValue, .cgPoint, &point) }
        if let v = ui.attr(el, kAXSizeAttribute) { AXValueGetValue(v as! AXValue, .cgSize, &size) }
        return CGRect(origin: point, size: size)
    }

    /// Whether the open chat is the bot.
    var isBotOpen: Bool {
        guard let window else { return false }
        return ui.first(in: window) { role($0) == kAXButtonRole && ui.text($0).contains(title) } != nil
    }

    private var messageList: AXUIElement? {
        window.flatMap { ui.first(in: $0) { role($0) == "AXList" } }
    }

    /// The chat pane (without the chat list), in screen points.
    var paneMinX: CGFloat? { messageList.map { frame($0).minX } }

    var messages: [String] { isBotOpen ? messageList.map { ui.children($0).map { ui.text($0) } } ?? [] : [] }

    /// Opens (and activates) the bot chat; `start` offers the Start button.
    func open(start: String? = nil) throws {
        let query = start.map { "&start=\($0)" } ?? ""
        guard let url = URL(string: "tg://resolve?domain=\(bot)\(query)") else { throw Failure("bad bot name") }
        NSWorkspace.shared.open(url)
        try ui.wait("bot chat") { isBotOpen ? true : nil }
        Thread.sleep(forTimeInterval: 1.5)
    }

    /// The newest message containing all of `parts`, once it arrives.
    func wait(forMessage parts: [String], excluding old: String? = nil) throws -> String {
        try ui.wait("bot message \(parts)", timeout: 45) {
            if !isBotOpen { try? open() }
            return messages.suffix(4).last { text in text != old && parts.allSatisfy(text.contains) }
        }
    }

    private func click(_ point: CGPoint) throws {
        guard isBotOpen else { throw Failure("chat changed before a click") }
        let source = CGEventSource(stateID: .hidSystemState)
        for type in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
            let event = CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: point, mouseButton: .left)
            // Telegram's inline buttons ignore clicks with a zero click count.
            if type != .mouseMoved { event?.setIntegerValueField(.mouseEventClickState, value: 1) }
            event?.post(tap: .cghidEventTap)
            Thread.sleep(forTimeInterval: 0.2)
        }
    }

    /// The Start bar is an unlabelled 40pt element at the bottom of the pane.
    func pressStart(code: String) throws {
        // Reopening the same start link would send the command a second time.
        if !isBotOpen { try open(start: code) }
        guard let window else { throw Failure("no Telegram window") }
        let bottom = frame(window).maxY
        let bar: AXUIElement = try ui.wait("Start button") {
            ui.first(in: window) {
                role($0) == "AXUnknown" && frame($0).height == 40 && frame($0).minY > bottom - 70
            }
        }
        try click(CGPoint(x: frame(bar).midX, y: frame(bar).midY))
    }

    /// Presses an inline button under the newest message, found by hit test
    /// so the click lands only on an element carrying `label`.
    func pressInline(_ label: String) throws {
        try open()
        guard let list = messageList, let last = ui.children(list).last else { throw Failure("no messages") }
        let y = frame(last).maxY - 20
        for offset in stride(from: CGFloat(60), through: 420, by: 40) {
            let point = CGPoint(x: frame(list).minX + offset, y: y)
            var hit: AXUIElement?
            AXUIElementCopyElementAtPosition(AXUIElementCreateSystemWide(), Float(point.x), Float(point.y), &hit)
            var owner: pid_t = 0
            if let hit, AXUIElementGetPid(hit, &owner) == .success, owner == pid, ui.text(hit).contains(label) {
                return try click(point)
            }
        }
        throw Failure("inline button \(label) not found")
    }
}

/// Keeps the chat watcher daemon from switching chats (its own send lock).
final class WatcherLock {
    private let path = NSHomeDirectory() + "/.local/state/telegram-watch/send-active.lock"
    private let timer: DispatchSourceTimer

    init() {
        let pid = String(getpid()), path = path
        timer = DispatchSource.makeTimerSource(queue: .global())
        timer.schedule(deadline: .now(), repeating: 20)
        timer.setEventHandler { try? pid.write(toFile: path, atomically: true, encoding: .utf8) }
        timer.resume()
    }

    func release() {
        timer.cancel()
        if (try? String(contentsOfFile: path, encoding: .utf8)) == String(getpid()) {
            try? FileManager.default.removeItem(atPath: path)
        }
    }
}
