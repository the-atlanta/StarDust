import Foundation

/// A news post published by the Stardust team.
struct NewsItem: Identifiable, Equatable, Sendable {
    let id = UUID()
    /// The post title.
    var title: String
    /// The post body.
    var body: String
    /// A preformatted publication date, such as `Today`.
    var date: String
    /// The author name.
    var author: String
    /// Whether the post is pinned to the top.
    var isPinned: Bool
    /// Whether the post has been read.
    var isRead: Bool
    /// The server's id; nil for demo posts.
    var postID: Int64?
}
