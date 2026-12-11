import AppKit
import StardustClient
import SwiftUI

/// A selectable, read-only AppKit text view for log output.
///
/// `NSTextView` is used instead of SwiftUI `Text` because it keeps selection,
/// copy and the find bar cheap over tens of thousands of lines, and because it
/// uses non-contiguous layout so only visible lines are laid out.
///
/// Lines are colored by level (DEBUG dimmed, INFO plain, WARN yellow,
/// ERROR red), timestamps are dimmed, and search matches are highlighted.
/// Clicking a line reports its entry index via `onSelectLine` so the viewer
/// can show a Console-style detail panel under the text.
struct LogTextView: NSViewRepresentable {
    /// The entries to display.
    let entries: [LauncherLogEntry]
    /// The query that produced `entries` (drives match highlighting).
    let query: LogQuery
    /// Whether the view should scroll to the end when the text changes.
    let follow: Bool
    /// Called with the entry index of a clicked line.
    var onSelectLine: ((Int) -> Void)?

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        scroll.borderType = .noBorder
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = false
        let view = ClickableTextView()
        view.isEditable = false
        view.isSelectable = true
        view.textContainerInset = NSSize(width: 8, height: 8)
        view.layoutManager?.allowsNonContiguousLayout = true
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.isAutomaticTextReplacementEnabled = false
        view.isAutomaticSpellingCorrectionEnabled = false
        view.isContinuousSpellCheckingEnabled = false
        view.isGrammarCheckingEnabled = false
        view.setAccessibilityLabel(String(localized: "Log contents"))
        scroll.documentView = view
        return scroll
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        guard let view = scroll.documentView as? ClickableTextView else { return }
        let signature = Self.signature(entries: entries, query: query)
        let changed = context.coordinator.signature != signature
        if changed {
            view.textStorage?.setAttributedString(Self.attributedString(entries: entries, query: query))
            context.coordinator.signature = signature
            context.coordinator.lineOffsets = Self.lineOffsets(entries: entries)
        }
        view.onLineSelected = { [weak coordinator = context.coordinator] characterIndex in
            guard let coordinator else { return }
            if let index = Self.entryIndex(atCharacterIndex: characterIndex, offsets: coordinator.lineOffsets) {
                onSelectLine?(index)
            }
        }
        if follow && (changed || !context.coordinator.follow) {
            view.scrollToEndOfDocument(nil)
        }
        context.coordinator.follow = follow
    }

    /// Character offsets at which each entry's rendered line starts.
    static func lineOffsets(entries: [LauncherLogEntry]) -> [Int] {
        var offsets: [Int] = []
        var total = 0
        for entry in entries {
            offsets.append(total)
            total += entry.rendered.utf16.count + 1 // + newline separator
        }
        return offsets
    }

    /// The entry index containing `characterIndex`, or `nil` when out of range.
    static func entryIndex(atCharacterIndex characterIndex: Int, offsets: [Int]) -> Int? {
        guard !offsets.isEmpty, characterIndex >= 0 else { return nil }
        var index = 0
        for (i, start) in offsets.enumerated() where start <= characterIndex {
            index = i
        }
        return index
    }

    /// A cheap identity for (entries, query) so unchanged updates skip layout.
    private static func signature(entries: [LauncherLogEntry], query: LogQuery) -> String {
        "\(entries.count)|\(entries.first?.timestamp.timeIntervalSince1970 ?? 0)|\(entries.last?.message ?? "")|\(query.mode)|\(query.pattern)"
    }

    /// The foreground color for a log level.
    nonisolated static func levelColor(_ level: LauncherLogLevel) -> NSColor {
        switch level {
        case .error: .systemRed
        case .warn: .systemYellow
        case .debug: .secondaryLabelColor
        case .trace: .tertiaryLabelColor
        case .info, .unknown: .labelColor
        }
    }

    /// Builds the attributed log text: level colors, dimmed timestamps and
    /// highlighted search matches (literal case-insensitive, or regex).
    nonisolated static func attributedString(entries: [LauncherLogEntry], query: LogQuery) -> NSAttributedString {
        let font = NSFont.monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        let highlight = NSColor.systemYellow.withAlphaComponent(0.38)
        let result = NSMutableAttributedString()

        let regex: NSRegularExpression? = if query.mode == .pcre2 && !query.pattern.isEmpty {
            try? NSRegularExpression(pattern: query.pattern)
        } else {
            nil
        }

        for (index, entry) in entries.enumerated() {
            if index > 0 {
                result.append(NSAttributedString(string: "\n", attributes: [.font: font]))
            }
            let line = entry.rendered
            let attributed = NSMutableAttributedString(
                string: line,
                attributes: [.font: font, .foregroundColor: levelColor(entry.level)]
            )
            // Dim the leading timestamp token.
            if let space = line.firstIndex(of: " ") {
                let stampRange = line.startIndex..<space
                attributed.addAttribute(
                    .foregroundColor, value: NSColor.secondaryLabelColor,
                    range: NSRange(stampRange, in: line)
                )
            }
            // Highlight search matches within this line.
            if !query.pattern.isEmpty {
                let full = NSRange(line.startIndex..<line.endIndex, in: line)
                let found: [NSRange]
                switch query.mode {
                case .text:
                    found = literalRanges(in: line, pattern: query.pattern)
                case .pcre2:
                    found = regex?.matches(in: line, range: full).map(\.range) ?? []
                }
                for range in found where range.location != NSNotFound && range.length > 0 {
                    attributed.addAttribute(.backgroundColor, value: highlight, range: range)
                }
            }
            result.append(attributed)
        }
        return result
    }

    /// All case-insensitive occurrences of `pattern` in `line`.
    private static func literalRanges(in line: String, pattern: String) -> [NSRange] {
        var ranges: [NSRange] = []
        var searchStart = line.startIndex
        while let hit = line.range(of: pattern, options: .caseInsensitive, range: searchStart..<line.endIndex) {
            ranges.append(NSRange(hit, in: line))
            searchStart = hit.upperBound
            if searchStart >= line.endIndex { break }
        }
        return ranges
    }

    /// Remembers the last rendered signature, line offsets and follow state.
    final class Coordinator {
        var signature = ""
        var lineOffsets: [Int] = []
        var follow = false
    }
}

/// An `NSTextView` that reports the character index of mouse-downs.
private final class ClickableTextView: NSTextView {
    /// Called with the character index under a mouse-down.
    var onLineSelected: ((Int) -> Void)?

    override func mouseDown(with event: NSEvent) {
        super.mouseDown(with: event)
        guard let layoutManager, let container = textContainer else { return }
        var point = convert(event.locationInWindow, from: nil)
        point.x -= textContainerInset.width
        point.y -= textContainerInset.height
        let glyph = layoutManager.glyphIndex(for: point, in: container)
        let character = layoutManager.characterIndexForGlyph(at: glyph)
        onLineSelected?(character)
    }
}
