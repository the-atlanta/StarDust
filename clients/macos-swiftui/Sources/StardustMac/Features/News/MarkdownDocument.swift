import Foundation

/// Block structure of a Markdown post, built from the presentation intents
/// of Foundation's parser (CommonMark plus tables and strikethrough).
indirect enum MarkdownBlock: Equatable {
    case heading(level: Int, text: AttributedString)
    case paragraph(AttributedString)
    case image(url: URL, alt: String)
    case code(language: String?, text: String)
    case quote([MarkdownBlock])
    case list(ordered: Bool, items: [MarkdownListItem])
    case table(rows: [[AttributedString]], alignments: [MarkdownAlignment])
    case rule
}

struct MarkdownListItem: Equatable {
    let number: Int
    /// Set for task list items (`- [ ]`, `- [x]`).
    let checked: Bool?
    let blocks: [MarkdownBlock]
}

enum MarkdownAlignment: Equatable { case leading, center, trailing }

enum MarkdownDocument {
    private struct Piece {
        /// Outermost block first.
        let path: [PresentationIntent.IntentType]
        let text: AttributedString
    }

    static func blocks(_ raw: String) -> [MarkdownBlock] {
        guard let parsed = try? AttributedString(markdown: raw, options: .init(interpretedSyntax: .full))
        else { return [.paragraph(AttributedString(raw))] }
        let pieces = parsed.runs.map { run in
            Piece(
                path: (run.presentationIntent?.components ?? []).reversed(),
                text: AttributedString(parsed[run.range]))
        }
        return build(Array(pieces), depth: 0)
    }

    /// Consecutive pieces sharing the block at `depth`.
    private static func groups(_ pieces: [Piece], depth: Int) -> [[Piece]] {
        var result: [[Piece]] = []
        var last: Int?
        for piece in pieces {
            let identity = piece.path.count > depth ? piece.path[depth].identity : nil
            if identity != nil, identity == last {
                result[result.count - 1].append(piece)
            } else {
                result.append([piece])
            }
            last = identity
        }
        return result
    }

    private static func joined(_ pieces: [Piece]) -> AttributedString {
        pieces.reduce(into: AttributedString()) { $0.append($1.text) }
    }

    private static func build(_ pieces: [Piece], depth: Int) -> [MarkdownBlock] {
        groups(pieces, depth: depth).flatMap { group -> [MarkdownBlock] in
            guard group[0].path.count > depth else { return inline(group) }
            switch group[0].path[depth].kind {
            case .header(let level):
                return [.heading(level: level, text: joined(group))]
            case .codeBlock(let language):
                let text = String(joined(group).characters)
                return [.code(language: language, text: text.hasSuffix("\n") ? String(text.dropLast()) : text)]
            case .thematicBreak:
                return [.rule]
            case .blockQuote:
                return [.quote(build(group, depth: depth + 1))]
            case .orderedList:
                return [.list(ordered: true, items: items(group, depth: depth + 1))]
            case .unorderedList:
                return [.list(ordered: false, items: items(group, depth: depth + 1))]
            case .table(let columns):
                return [table(group, depth: depth + 1, columns: columns)]
            default:
                return inline(group)
            }
        }
    }

    /// A paragraph; pictures inside it become blocks of their own.
    private static func inline(_ pieces: [Piece]) -> [MarkdownBlock] {
        var result: [MarkdownBlock] = []
        var text = AttributedString()
        func flush() {
            if !String(text.characters).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                result.append(.paragraph(text))
            }
            text = AttributedString()
        }
        for piece in pieces {
            if let url = piece.text.runs.first?.imageURL {
                flush()
                result.append(.image(url: url, alt: String(piece.text.characters)))
            } else {
                text.append(piece.text)
            }
        }
        flush()
        return result
    }

    private static func items(_ pieces: [Piece], depth: Int) -> [MarkdownListItem] {
        groups(pieces, depth: depth).map { group in
            var number = 1
            if group[0].path.count > depth, case .listItem(let ordinal) = group[0].path[depth].kind {
                number = ordinal
            }
            var content = group
            var checked: Bool?
            let head = String(content[0].text.characters.prefix(4))
            if ["[ ] ", "[x] ", "[X] "].contains(head) {
                checked = head != "[ ] "
                var text = content[0].text
                text.characters.removeFirst(4)
                content[0] = Piece(path: content[0].path, text: text)
            }
            return MarkdownListItem(number: number, checked: checked, blocks: build(content, depth: depth + 1))
        }
    }

    private static func table(
        _ pieces: [Piece], depth: Int, columns: [PresentationIntent.TableColumn]
    ) -> MarkdownBlock {
        let rows = groups(pieces, depth: depth).map { row -> [AttributedString] in
            var cells = Array(repeating: AttributedString(), count: columns.count)
            for cell in groups(row, depth: depth + 1) where cell[0].path.count > depth + 1 {
                if case .tableCell(let index) = cell[0].path[depth + 1].kind, cells.indices.contains(index) {
                    cells[index] = joined(cell)
                }
            }
            return cells
        }
        let alignments = columns.map { column -> MarkdownAlignment in
            switch column.alignment {
            case .center: .center
            case .right: .trailing
            default: .leading
            }
        }
        return .table(rows: rows, alignments: alignments)
    }
}
