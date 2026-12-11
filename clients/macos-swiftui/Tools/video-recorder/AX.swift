import AppKit
import ApplicationServices

/// Drives one app purely through its accessibility tree: no coordinates.
struct AXDriver {
    let pid: pid_t
    var root: AXUIElement { AXUIElementCreateApplication(pid) }

    func attr(_ el: AXUIElement, _ name: String) -> AnyObject? {
        var value: AnyObject?
        guard AXUIElementCopyAttributeValue(el, name as CFString, &value) == .success else { return nil }
        return value
    }

    func children(_ el: AXUIElement) -> [AXUIElement] {
        attr(el, kAXChildrenAttribute) as? [AXUIElement] ?? []
    }

    func first(in el: AXUIElement, depth: Int = 0, where match: (AXUIElement) -> Bool) -> AXUIElement? {
        if match(el) { return el }
        guard depth < 30 else { return nil }
        for child in children(el) {
            if let found = first(in: child, depth: depth + 1, where: match) { return found }
        }
        return nil
    }

    func find(_ id: String) -> AXUIElement? {
        first(in: root) { attr($0, kAXIdentifierAttribute) as? String == id }
    }

    func text(_ el: AXUIElement) -> String {
        [kAXValueAttribute, kAXTitleAttribute, kAXDescriptionAttribute]
            .compactMap { attr(el, $0) as? String }.joined(separator: " ")
    }

    func enabled(_ el: AXUIElement) -> Bool { attr(el, kAXEnabledAttribute) as? Bool ?? true }

    /// Polls until `probe` yields a value; fails the run with the visible tree ids.
    @discardableResult
    func wait<T>(_ what: String, timeout: Double = 30, _ probe: () -> T?) throws -> T {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end {
            if let value = probe() { return value }
            Thread.sleep(forTimeInterval: 0.3)
        }
        throw Failure("timed out waiting for \(what); on screen: \(visible())")
    }

    @discardableResult
    func element(_ id: String, timeout: Double = 30) throws -> AXUIElement {
        try wait(id, timeout: timeout) { find(id) }
    }

    func press(_ id: String, timeout: Double = 30) throws {
        let el: AXUIElement = try wait("enabled \(id)", timeout: timeout) { find(id).flatMap { enabled($0) ? $0 : nil } }
        try check(AXUIElementPerformAction(el, kAXPressAction as CFString), "press \(id)")
    }

    /// Presses the segment (or child control) of `id` labelled `label`.
    func press(_ id: String, child label: String) throws {
        let group = try element(id)
        let target: AXUIElement = try wait("\(label) in \(id)") {
            first(in: group) { text($0).contains(label) }
        }
        try check(AXUIElementPerformAction(target, kAXPressAction as CFString), "press \(label)")
    }

    /// Fills a field one character at a time, visibly on camera. Goes
    /// through AX rather than synthetic key events, which are dropped
    /// under secure input and depend on focus and keyboard layout.
    func type(_ string: String, into id: String) throws {
        let el = try element(id)
        let secure = attr(el, kAXSubroleAttribute) as? String == kAXSecureTextFieldSubrole
        try check(AXUIElementSetAttributeValue(el, kAXFocusedAttribute as CFString, kCFBooleanTrue), "focus \(id)")
        Thread.sleep(forTimeInterval: 0.4)
        var typed = ""
        for character in string {
            typed.append(character)
            // Secure fields refuse text insertion but accept a new value.
            let (name, text) = secure
                ? (kAXValueAttribute, typed) : (kAXSelectedTextAttribute, String(character))
            try check(AXUIElementSetAttributeValue(el, name as CFString, text as CFString), "type into \(id)")
            Thread.sleep(forTimeInterval: 0.11)
        }
        if secure { try check(AXUIElementPerformAction(el, kAXConfirmAction as CFString), "commit \(id)") }
        try wait("text in \(id)", timeout: 5) {
            (attr(el, kAXValueAttribute) as? String)?.count == string.count ? true : nil
        }
    }

    /// Identifiers and static texts currently exposed, for failure reports.
    func visible() -> String {
        var seen: [String] = []
        _ = first(in: root) { el in
            if let id = attr(el, kAXIdentifierAttribute) as? String, !id.hasPrefix("_") { seen.append(id) }
            if attr(el, kAXRoleAttribute) as? String == kAXStaticTextRole { seen.append("'\(text(el))'") }
            return false
        }
        return seen.prefix(60).joined(separator: ", ")
    }

    private func check(_ code: AXError, _ what: String) throws {
        guard code == .success else { throw Failure("\(what) failed: AXError \(code.rawValue)") }
    }
}

struct Failure: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}
