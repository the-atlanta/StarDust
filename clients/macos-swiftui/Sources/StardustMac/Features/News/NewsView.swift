import SwiftUI

/// The news screen: posts open in place (list → detail), never in a browser.
struct NewsView: View {
    @Environment(AppState.self) private var app
    /// The post currently open in detail, if any.
    @State private var selectedID: UUID?

    var body: some View {
        if let item = app.news.first(where: { $0.id == selectedID }) {
            NewsDetailView(item: item) { selectedID = nil }
        } else {
            list
        }
    }

    private var list: some View {
        List(app.news) { item in
            // The identifier goes on the Button itself, not inside its
            // label: on the label it concatenates with inherited ids
            // ("news.row.x-news.row.x-…") and never matches exactly.
            Button {
                select(item)
            } label: {
                row(item)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier(AccessibilityID.newsRow(item.title))
        }
        .overlay {
            if app.news.isEmpty { ContentUnavailableView("No News", systemImage: "newspaper") }
        }
        .task { await app.fetchNews() }
        .toolbar {
            ToolbarItem {
                Button("Mark All as Read") { app.markAllNewsRead(); app.rememberReadNews() }
                    .accessibilityIdentifier(AccessibilityID.newsMarkAllRead)
            }
        }
    }

    /// Plain-text list excerpt: skips Markdown heading lines and strips
    /// leading emphasis markers so the list never shows raw `##` syntax.
    static func excerpt(of body: String) -> String {
        for line in body.split(separator: "\n", omittingEmptySubsequences: true) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("#") { continue }
            return trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "*_ "))
                .split(separator: "\n").first.map(String.init) ?? trimmed
        }
        return ""
    }

    /// Opens a post and marks it read.
    private func select(_ item: NewsItem) {
        if let index = app.news.firstIndex(where: { $0.id == item.id }) {
            app.news[index].isRead = true
            app.rememberReadNews()
        }
        selectedID = item.id
    }

    private func row(_ item: NewsItem) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                if item.isPinned {
                    Image(systemName: "pin.fill")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .accessibilityLabel(Text("Pinned"))
                }
                if !item.isRead {
                    Circle()
                        .fill(.tint)
                        .frame(width: 5, height: 5)
                        .accessibilityLabel(Text("Unread"))
                }
                Text(item.author).font(.caption).foregroundStyle(.secondary)
                Text("·").foregroundStyle(.tertiary)
                Text(item.date).font(.caption).foregroundStyle(.tertiary)
                Spacer()
            }
            Text(item.title)
                .font(.headline)
                .multilineTextAlignment(.leading)
            Text(Self.excerpt(of: item.body))
                .foregroundStyle(.secondary)
                .lineLimit(2)
                .multilineTextAlignment(.leading)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }
}
