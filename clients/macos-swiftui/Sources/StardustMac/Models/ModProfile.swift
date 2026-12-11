/// A curated set of mods tuned for one goal.
enum ModProfile: String, CaseIterable, Identifiable, Sendable {
    /// The default set: maximum frames per second.
    case performance
    /// The visual set: shaders and detailed packs.
    case quality
    /// The user's own set: every mod unlocked, plus their memory,
    /// JVM arguments and Java choice from the game preferences.
    case custom

    var id: String { rawValue }

    /// The localized profile name.
    var title: String {
        switch self {
        case .performance: String(localized: "Performance")
        case .quality: String(localized: "Quality")
        case .custom: String(localized: "Custom")
        }
    }

    /// The localized one-line explanation.
    var summary: String {
        switch self {
        case .performance: String(localized: "More FPS, fewer effects")
        case .quality: String(localized: "Shaders and detailed packs")
        case .custom: String(localized: "Every mod unlocked, your own settings")
        }
    }
}
