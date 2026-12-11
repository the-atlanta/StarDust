import Foundation
import StardustClient

/// Live content from the core: optional mods and the news feed.
extension AppState {
    private static let readNewsKey = "news.read"

    /// Turns an optional mod on or off and re-reads the list.
    func toggleLiveMod(_ mod: ModChoice) async {
        do {
            try await backend.setContentEnabled(modID: mod.modID, enabled: !mod.enabled)
            liveMods = try await backend.modChoices()
        } catch {
            toast(Self.humanErrorText(error), icon: "exclamationmark.triangle.fill")
        }
    }

    /// Replaces the feed with the server's; keeps the old one on failure.
    func fetchNews() async {
        guard !isMock, let posts = try? await backend.news() else {
            if !isMock, news.first?.postID == nil { news = [] }
            return
        }
        let read = Set(UserDefaults.standard.stringArray(forKey: Self.readNewsKey) ?? [])
        news = posts.sorted { ($0.pinned ? 1 : 0, $0.createdAt) > ($1.pinned ? 1 : 0, $1.createdAt) }
            .map { post in
                NewsItem(
                    title: post.title, body: post.markdown, date: Self.newsDate(post.createdAt),
                    author: post.author, isPinned: post.pinned,
                    isRead: read.contains(String(post.id)), postID: post.id)
            }
    }

    func rememberReadNews() {
        let ids = news.filter(\.isRead).compactMap { $0.postID.map(String.init) }
        if !ids.isEmpty { UserDefaults.standard.set(ids, forKey: Self.readNewsKey) }
    }

    static func newsDate(_ rfc3339: String) -> String {
        let day = Date.ISO8601FormatStyle().year().month().day()
        guard let date = try? day.parse(String(rfc3339.prefix(10))) else { return "" }
        return date.formatted(date: .abbreviated, time: .omitted)
    }
}
