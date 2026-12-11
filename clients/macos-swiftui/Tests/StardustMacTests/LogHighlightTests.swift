import AppKit
import Foundation
import StardustClient
import XCTest

@testable import StardustMac

/// Tests for the log view's level colors, dimmed timestamps and highlights.
final class LogHighlightTests: XCTestCase {
    private func entry(_ message: String, level: LauncherLogLevel) -> LauncherLogEntry {
        .init(timestamp: Date(timeIntervalSince1970: 0), source: .game, level: level, target: "test", message: message)
    }

    private func color(at range: NSRange, in text: NSAttributedString) -> NSColor? {
        text.attribute(.foregroundColor, at: range.location, effectiveRange: nil) as? NSColor
    }

    private func close(_ a: NSColor?, _ b: NSColor) -> Bool {
        guard let a else { return false }
        guard let ca = a.cgColor.components, let cb = b.cgColor.components else { return false }
        return zip(ca, cb).allSatisfy { abs($0.0 - $0.1) < 0.02 }
    }

    func testLevelColorsAndDimTimestamp() {
        let entries = [
            entry("boom happened", level: .error),
            entry("careful now", level: .warn),
            entry("some detail", level: .debug),
            entry("routine", level: .info),
        ]
        let text = LogTextView.attributedString(entries: entries, query: LogQuery())
        let lines = text.string.split(separator: "\n", omittingEmptySubsequences: false)
        XCTAssertEqual(lines.count, 4)
        var offset = 0
        let expected: [NSColor] = [.systemRed, .systemYellow, .secondaryLabelColor, .labelColor]
        for (index, line) in lines.enumerated() {
            // Sample after the timestamp token (which is dimmed for every line).
            let range = NSRange(location: offset + 24, length: 1)
            XCTAssertTrue(close(color(at: range, in: text), expected[index]), "line \(index) color")
            let timestamp = NSRange(location: offset, length: 12)
            XCTAssertTrue(close(color(at: timestamp, in: text), .secondaryLabelColor), "timestamp dim line \(index)")
            offset += line.utf16.count + 1
        }
    }

    func testLiteralHighlightIsCaseInsensitive() {
        let entries = [entry("the Needle moves", level: .info)]
        let text = LogTextView.attributedString(entries: entries, query: LogQuery(pattern: "needle"))
        let needleRange = (text.string as NSString).range(of: "Needle")
        XCTAssertNotEqual(needleRange.location, NSNotFound)
        let background = text.attribute(.backgroundColor, at: needleRange.location, effectiveRange: nil)
        XCTAssertNotNil(background)
    }

    func testRegexHighlight() {
        let entries = [entry("error code 42 failed", level: .info)]
        let text = LogTextView.attributedString(
            entries: entries,
            query: LogQuery(mode: .pcre2, pattern: "err.r code \\d+")
        )
        let match = (text.string as NSString).range(of: "error code 42")
        XCTAssertNotEqual(match.location, NSNotFound)
        let background = text.attribute(.backgroundColor, at: match.location + 2, effectiveRange: nil)
        XCTAssertNotNil(background)
    }

    func testInvalidRegexDoesNotCrashOrHighlight() {
        let entries = [entry("anything ( here", level: .info)]
        let text = LogTextView.attributedString(
            entries: entries,
            query: LogQuery(mode: .pcre2, pattern: "(")
        )
        var foundBackground = false
        text.enumerateAttribute(.backgroundColor, in: NSRange(location: 0, length: text.length)) { value, _, _ in
            if value != nil { foundBackground = true }
        }
        XCTAssertFalse(foundBackground)
        XCTAssertTrue(text.string.contains("anything"))
    }

    func testEmptyPatternHasNoHighlights() {
        let entries = [entry("plain line", level: .info)]
        let text = LogTextView.attributedString(entries: entries, query: LogQuery())
        var foundBackground = false
        text.enumerateAttribute(.backgroundColor, in: NSRange(location: 0, length: text.length)) { value, _, _ in
            if value != nil { foundBackground = true }
        }
        XCTAssertFalse(foundBackground)
    }
}
