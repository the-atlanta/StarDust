import SwiftUI

/// A single news post opened inside the launcher (never in the browser).
///
/// The body is Markdown, rendered block by block by `MarkdownView`.
struct NewsDetailView: View {
    /// The post to show.
    let item: NewsItem
    /// Returns to the news list.
    var onBack: () -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Button("Back", systemImage: "chevron.left") { onBack() }
                    .accessibilityIdentifier(AccessibilityID.newsBack)
                    .buttonStyle(.plain)
                    .foregroundStyle(.tint)
                Text(item.title)
                    .font(.title.bold())
                HStack(spacing: 8) {
                    Text(item.author)
                    Text("·").foregroundStyle(.tertiary)
                    Text(item.date).foregroundStyle(.secondary)
                }
                .font(.callout)
                .foregroundStyle(.secondary)
                MarkdownView(blocks: MarkdownDocument.blocks(item.body))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxWidth: 720, alignment: .leading)
            .padding(28)
        }
    }

    /// Inline-and-block Markdown as one string, plain text on failure
    /// (used where only text is needed).
    static func attributedMarkdown(_ raw: String) -> AttributedString {
        (try? AttributedString(markdown: raw, options: .init(interpretedSyntax: .full))) ?? AttributedString(raw)
    }
}
