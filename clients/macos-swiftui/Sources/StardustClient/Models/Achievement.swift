import Foundation

/// One item reward of an achievement (`AchievementRewardItem`).
public struct AchievementRewardItem: Equatable, Sendable, Hashable {
    /// Item identifier, e.g. "minecraft:elytra" (namespace optional).
    public var id: String
    public var count: Int64

    public init(id: String, count: Int64) {
        self.id = id
        self.count = count
    }
}

/// One achievement as reported by the core (`AchievementsService`).
/// The core owns the data; the client only renders it.
public struct Achievement: Equatable, Sendable, Hashable, Identifiable {
    /// Stable identifier, e.g. "blazeandcave:adventure/a_chiptune_relic".
    public var id: String
    public var title: String
    public var description: String
    /// SF Symbol name for the icon (fallback: the category icon).
    public var icon: String
    public var locked: Bool
    /// Hidden achievements are shown only once started (progress made
    /// or unlocked); the filtering lives in the view.
    public var hidden: Bool
    public var progressCurrent: Int64?
    public var progressTotal: Int64?
    /// Reward caption assembled by the core, e.g. "+200 XP" or "Элитра".
    public var rewardText: String
    /// Category slug, e.g. "adventure".
    public var category: String
    /// ISO-8601 unlock timestamp when known.
    public var unlockedAt: String?
    /// Difficulty tier slug: task/goal/challenge/super_challenge/
    /// milestone/hidden/advancement_legend (empty when unknown).
    public var tier: String
    /// Frame slug from the dataset (empty when unknown).
    public var frame: String
    /// Points for the tier, when the core computed them.
    public var points: Int64?
    /// Tier color: "#RRGGBB" hex or a palette name (dark_purple, gold…).
    public var color: String
    /// Minecraft item id used as the row icon, when known
    /// (e.g. "minecraft:elytra"); the client maps it to a symbol.
    public var iconItem: String
    /// XP reward, when the core reported it separately.
    public var rewardXP: Int64?
    /// Item rewards (empty when none).
    public var rewardItems: [AchievementRewardItem]
    /// Parent achievement id (mock dataset only; the wire has none yet).
    public var parent: String?
    /// Human criteria summary (mock dataset only, e.g. trigger counts).
    public var criteriaText: String?

    public init(
        id: String, title: String, description: String, icon: String,
        locked: Bool, hidden: Bool,
        progressCurrent: Int64? = nil, progressTotal: Int64? = nil,
        rewardText: String, category: String, unlockedAt: String? = nil,
        tier: String = "", frame: String = "", points: Int64? = nil,
        color: String = "", iconItem: String = "", rewardXP: Int64? = nil,
        rewardItems: [AchievementRewardItem] = [],
        parent: String? = nil, criteriaText: String? = nil
    ) {
        self.id = id
        self.title = title
        self.description = description
        self.icon = icon
        self.locked = locked
        self.hidden = hidden
        self.progressCurrent = progressCurrent
        self.progressTotal = progressTotal
        self.rewardText = rewardText
        self.category = category
        self.unlockedAt = unlockedAt
        self.tier = tier
        self.frame = frame
        self.points = points
        self.color = color
        self.iconItem = iconItem
        self.rewardXP = rewardXP
        self.rewardItems = rewardItems
        self.parent = parent
        self.criteriaText = criteriaText
    }

    /// Whether any progress has been made (started).
    public var hasStarted: Bool { (progressCurrent ?? 0) > 0 || !locked }
}

/// Where an achievements payload came from. The tab is visible only
/// for demo data or real server data; `unavailable` hides it entirely
/// (live core whose server/mod has not shipped achievements yet).
public enum AchievementsSource: Equatable, Sendable {
    case demo
    case server
    case unavailable
}

/// The full achievements response.
public struct AchievementsResult: Equatable, Sendable {
    public var items: [Achievement]
    public var source: AchievementsSource
    /// Short reason code when unavailable, e.g.
    /// "achievements.server_not_updated" (empty otherwise).
    public var unavailableReason: String

    public init(items: [Achievement], source: AchievementsSource, unavailableReason: String = "") {
        self.items = items
        self.source = source
        self.unavailableReason = unavailableReason
    }
}
