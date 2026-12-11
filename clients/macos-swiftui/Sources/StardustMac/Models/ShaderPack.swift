import Foundation

/// A shader pack available to the build.
struct ShaderPack: Identifiable, Equatable, Sendable {
    let id = UUID()
    /// The shader name, as published.
    var name: String
    /// The author or team.
    var author: String
    /// A preformatted download count, such as `42M`.
    var downloads: String
    /// Whether the pack is installed in the build.
    var isInstalled: Bool
}
