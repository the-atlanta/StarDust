import StardustClient
import SwiftUI

/// Tier/colour and item-icon presentation helpers shared by the
/// Achievements list and its detail sheet.
enum AchievementPresentation {

    /// Resolves a core color string ("#RRGGBB" or a palette name)
    /// to a SwiftUI color. Unknown names fall back to green (task).
    static func tierColor(_ raw: String) -> Color {
        if raw.hasPrefix("#"), raw.count == 7, let value = UInt32(raw.dropFirst(), radix: 16) {
            return Color(
                red: Double((value >> 16) & 0xFF) / 255,
                green: Double((value >> 8) & 0xFF) / 255,
                blue: Double(value & 0xFF) / 255)
        }
        switch raw {
        case "dark_purple": return Color(red: 0.45, green: 0.25, blue: 0.75)
        case "yellow": return .yellow
        case "light_purple": return Color(red: 0.85, green: 0.70, blue: 1.0)
        case "gold": return Color(red: 0.95, green: 0.70, blue: 0.20)
        default: return .green
        }
    }

    /// Human tier label: "super_challenge" → "Super challenge".
    static func tierTitle(_ tier: String) -> String {
        let words = tier.replacingOccurrences(of: "_", with: " ")
        return words.prefix(1).uppercased() + words.dropFirst()
    }

    /// SF Symbol for a Minecraft item id (namespace stripped).
    /// Returns nil for unmapped items — callers fall back to the
    /// category icon.
    static func itemSymbol(_ itemID: String) -> String? {
        let name = itemID.split(separator: ":").last.map(String.init) ?? itemID
        return Self.itemSymbols[name]
    }

    /// Human-readable item name: "minecraft:music_disc_relic"
    /// → "Music Disc Relic".
    static func itemName(_ itemID: String) -> String {
        let path = itemID.split(separator: "/").last.map(String.init) ?? itemID
        let name = path.split(separator: ":").last.map(String.init) ?? path
        return name.split(separator: "_")
            .map { $0.prefix(1).uppercased() + $0.dropFirst() }
            .joined(separator: " ")
    }

    /// The symbol shown for an achievement: its item icon when mapped,
    /// otherwise the core-provided category symbol.
    static func icon(for item: Achievement) -> String {
        if let symbol = itemSymbol(item.iconItem) { return symbol }
        return item.icon.isEmpty ? "trophy" : item.icon
    }

    private static let itemSymbols: [String: String] = [
        "elytra": "bird",
        "diamond": "diamond",
        "emerald": "hexagon",
        "amethyst_shard": "sparkles",
        "gold_block": "square.fill",
        "clock": "clock",
        "filled_map": "map",
        "paperplaneIcon": "paperplane",
        "netherite_chestplate": "shield.fill",
        "diamond_boots": "figure.walk",
        "iron_sword": "sword",
        "potion": "testtube.2",
        "music_disc_relic": "opticaldisc",
        "music_disc_chirp": "opticaldisc",
        "jukebox": "music.note",
        "chainmail_chestplate": "tshirt",
        "leather_chestplate": "tshirt",
        "oak_door": "door.left.hand.closed",
        "heavy_core": "cube.fill",
        "cod": "fish",
        "salmon": "fish",
        "breeze_rod": "wind",
        "echo_shard": "scalars",
        "brush": "paintbrush",
    ]
}

