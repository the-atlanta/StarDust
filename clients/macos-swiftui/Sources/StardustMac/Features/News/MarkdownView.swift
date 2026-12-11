import SwiftUI

/// Renders parsed Markdown blocks; the one renderer for demo and real news.
struct MarkdownView: View {
    let blocks: [MarkdownBlock]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                view(for: block)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func view(for block: MarkdownBlock) -> some View {
        switch block {
        case .heading(let level, let text):
            Text(text)
                .font(Self.headingFont(level))
                .foregroundStyle(level == 6 ? .secondary : .primary)
        case .paragraph(let text):
            Text(text).fixedSize(horizontal: false, vertical: true)
        case .image(let url, let alt):
            NewsPicture(url: url).accessibilityLabel(Text(alt))
        case .code(_, let text):
            Text(text)
                .font(.system(.callout, design: .monospaced))
                .fixedSize(horizontal: false, vertical: true)
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))
        case .quote(let inner):
            MarkdownView(blocks: inner)
                .foregroundStyle(.secondary)
                .padding(.leading, 14)
                .overlay(alignment: .leading) {
                    Capsule().fill(.tertiary).frame(width: 3)
                }
        case .list(let ordered, let items):
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        marker(item, ordered: ordered)
                        MarkdownView(blocks: item.blocks)
                    }
                }
            }
        case .table(let rows, let alignments):
            table(rows, alignments: alignments)
        case .rule:
            Divider()
        }
    }

    @ViewBuilder
    private func marker(_ item: MarkdownListItem, ordered: Bool) -> some View {
        if let checked = item.checked {
            Image(systemName: checked ? "checkmark.square.fill" : "square")
                .foregroundStyle(checked ? Color.accentColor : .secondary)
                .accessibilityLabel(Text(checked ? "Done" : "Not done"))
        } else {
            Text(verbatim: ordered ? "\(item.number)." : "•")
                .foregroundStyle(.secondary)
                .monospacedDigit()
        }
    }

    private func table(_ rows: [[AttributedString]], alignments: [MarkdownAlignment]) -> some View {
        Grid(horizontalSpacing: 18, verticalSpacing: 6) {
            ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                GridRow {
                    ForEach(Array(row.enumerated()), id: \.offset) { column, cell in
                        Text(cell)
                            .fontWeight(index == 0 ? .semibold : .regular)
                            .gridColumnAlignment(Self.alignment(alignments, column))
                    }
                }
                if index < rows.count - 1 {
                    Divider().gridCellUnsizedAxes(.horizontal)
                }
            }
        }
        .padding(10)
        .background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 8))
    }

    private static func alignment(_ all: [MarkdownAlignment], _ column: Int) -> HorizontalAlignment {
        guard all.indices.contains(column) else { return .leading }
        switch all[column] {
        case .leading: return .leading
        case .center: return .center
        case .trailing: return .trailing
        }
    }

    private static func headingFont(_ level: Int) -> Font {
        switch level {
        case 1: .largeTitle.bold()
        case 2: .title.bold()
        case 3: .title2.bold()
        case 4: .title3.bold()
        case 5: .headline
        default: .subheadline.bold()
        }
    }
}
