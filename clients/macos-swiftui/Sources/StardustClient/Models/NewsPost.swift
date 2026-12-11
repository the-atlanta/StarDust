import Foundation

/// A news post as the core serves it.
public struct NewsPost: Sendable, Equatable, Identifiable {
    public let id: Int64
    public let title: String
    public let markdown: String
    public let author: String
    public let pinned: Bool
    /// RFC 3339.
    public let createdAt: String

    public init(id: Int64, title: String, markdown: String, author: String, pinned: Bool, createdAt: String) {
        self.id = id
        self.title = title
        self.markdown = markdown
        self.author = author
        self.pinned = pinned
        self.createdAt = createdAt
    }
}
