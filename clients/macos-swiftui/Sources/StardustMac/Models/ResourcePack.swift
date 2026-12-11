import Foundation

/// A resource pack available to the build.
struct ResourcePack: Identifiable, Equatable, Sendable {
    let id = UUID()
    /// The pack name, as published.
    var name: String
    /// The author or team.
    var author: String
    /// The formatted download size, such as `18 MB`.
    var size: String
    /// Whether the pack is installed in the build.
    var isInstalled: Bool
}
