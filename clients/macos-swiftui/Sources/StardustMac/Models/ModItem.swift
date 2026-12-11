import Foundation

/// One mod in the managed build.
struct ModItem: Identifiable, Equatable, Sendable {
    let id = UUID()
    /// The mod name, as published.
    var name: String
    /// A short localized description.
    var summary: String
    /// The download size in megabytes.
    var sizeMB: Double
    /// Whether the mod is optional in the build.
    var isOptional: Bool
    /// Whether the mod is enabled in the game.
    var isEnabled: Bool
    /// The profile the mod belongs to, or `nil` when it is shared.
    var profile: ModProfile?
    /// Names of enabled mods that conflict with this one.
    var conflictsWith: [String] = []
    /// Whether the mod is locked because another profile is selected.
    var isLocked: Bool = false
}
