import Foundation

/// Demo achievements for `--mock`: the full blazeandcave dataset
/// (1205 items) bundled as `AchievementsDataset.json` (a copy of the
/// core's `core/src/demo/achievements_metadata.json` — one source of
/// truth). The mapping mirrors the core demo service exactly:
/// FNV-1a(id) % 3 == 0 → unlocked, the same tier/points/color tables
/// and the same reward-text rule, so mock and core-demo tabs match.
extension MockLauncherBackend {

    public func achievements() -> AchievementsResult {
        if let cached {
            return AchievementsResult(items: cached, source: .demo)
        }
        guard let url = Bundle.main.url(forResource: "AchievementsDataset", withExtension: "json"),
              let data = try? Data(contentsOf: url),
              let items = Self.mapDataset(data) else {
            ClientLogStore.shared.append(
                source: .launcher, level: .warn, target: "mock",
                message: "achievements dataset missing or unparsable in bundle")
            return AchievementsResult(items: [], source: .demo)
        }
        cached = items
        return AchievementsResult(items: items, source: .demo)
    }

    /// Maps raw dataset JSON to achievements (same rules as the core
    /// demo service). Exposed for tests.
    public static func mapDataset(_ data: Data) -> [Achievement]? {
        guard let raw = try? JSONDecoder().decode([RawItem].self, from: data) else { return nil }
        return raw.map(mapItem)
    }

    // MARK: - Dataset mirror of core/src/demo/achievements.rs

    struct RawItem: Decodable {
        var id: String
        var parent: String?
        var category: String?
        var titleRu: String?
        var descriptionRu: String?
        var titleEn: String?
        var descriptionEn: String?
        var titleKey: String?
        var descriptionKey: String?
        var frame: String?
        var tier: String?
        var iconItem: String?
        var hidden: Bool?
        var criteriaSummary: RawCriteria?
        var rewardItems: [RawReward]?
        var rewardXP: Int64?

        enum CodingKeys: String, CodingKey {
            case id, parent, category, frame, tier, hidden
            case titleRu = "title_ru", descriptionRu = "description_ru"
            case titleEn = "title_en", descriptionEn = "description_en"
            case titleKey = "title_key", descriptionKey = "description_key"
            case iconItem = "icon_item"
            case criteriaSummary = "criteria_summary"
            case rewardItems = "reward_items"
            case rewardXP = "reward_xp"
        }
    }

    struct RawCriteria: Decodable {
        var count: Int64?
        var triggers: [String: Int64]?
    }

    struct RawReward: Decodable {
        var id: String
        var count: Int64
    }

    static func fnv1a(_ text: String) -> UInt64 {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01b3
        }
        return hash
    }

    static func mapItem(_ raw: RawItem) -> Achievement {
        let hash = fnv1a(raw.id)
        let unlocked = hash % 3 == 0
        let tier = tierOf(raw)
        let category = raw.category ?? ""
        let rewards = (raw.rewardItems ?? []).map { AchievementRewardItem(id: $0.id, count: $0.count) }
        let criteriaCount = raw.criteriaSummary?.count.flatMap { $0 > 0 ? $0 : nil }
        let progressCurrent: Int64?
        let progressTotal: Int64?
        switch criteriaCount {
        case let .some(total):
            progressCurrent = unlocked ? total : Int64(hash % UInt64(total))
            progressTotal = total
        case .none:
            progressCurrent = nil
            progressTotal = nil
        }
        let rewardText: String
        if rewards.contains(where: { $0.id.contains("elytra") }) {
            rewardText = "Элитра"
        } else if let xp = raw.rewardXP, xp > 0 {
            rewardText = "+\(xp) XP"
        } else if let first = rewards.first {
            rewardText = first.id
        } else {
            rewardText = ""
        }
        return Achievement(
            id: raw.id,
            title: pickText(ru: raw.titleRu, en: raw.titleEn, key: raw.titleKey, id: raw.id),
            description: pickText(ru: raw.descriptionRu, en: raw.descriptionEn, key: raw.descriptionKey, id: raw.id),
            icon: iconForCategory(category),
            locked: !unlocked,
            hidden: tier == "hidden" || raw.hidden == true,
            progressCurrent: progressCurrent,
            progressTotal: progressTotal,
            rewardText: rewardText,
            category: category,
            unlockedAt: unlocked ? "2026-11-01T12:00:00Z" : nil,
            tier: tier,
            frame: nonEmpty(raw.frame) ?? "task",
            points: pointsForTier(tier),
            color: colorForTier(tier),
            iconItem: raw.iconItem ?? "",
            rewardXP: raw.rewardXP,
            rewardItems: rewards,
            parent: raw.parent,
            criteriaText: criteriaText(raw))
    }

    static func nonEmpty(_ text: String?) -> String? {
        guard let text, !text.isEmpty else { return nil }
        return text
    }

    static func tierOf(_ raw: RawItem) -> String {
        nonEmpty(raw.tier) ?? nonEmpty(raw.frame) ?? "task"
    }

    static func pickText(ru: String?, en: String?, key: String?, id: String) -> String {
        nonEmpty(ru) ?? nonEmpty(en) ?? nonEmpty(key) ?? id
    }

    static func pointsForTier(_ tier: String) -> Int64 {
        switch tier {
        case "goal": 2
        case "challenge": 5
        case "super_challenge": 20
        case "milestone": 50
        case "hidden": 0
        case "advancement_legend": 500
        default: 1
        }
    }

    static func colorForTier(_ tier: String) -> String {
        switch tier {
        case "goal": "#75E1FF"
        case "challenge": "dark_purple"
        case "super_challenge": "#FF2A2A"
        case "milestone": "yellow"
        case "hidden": "light_purple"
        case "advancement_legend": "gold"
        default: "green"
        }
    }

    static func iconForCategory(_ category: String) -> String {
        switch category {
        case "adventure": "compass"
        case "animal": "pawprint"
        case "bacap": "gift"
        case "biomes": "mountain.2"
        case "building": "building.columns"
        case "challenges": "trophy"
        case "enchanting": "sparkles"
        case "end": "moon.stars"
        case "farming": "leaf"
        case "mining": "hammer"
        case "monsters": "shield.slash"
        case "nether": "flame"
        default: "star"
        }
    }

    static func criteriaText(_ raw: RawItem) -> String? {
        guard let triggers = raw.criteriaSummary?.triggers, !triggers.isEmpty else { return nil }
        return triggers.keys.sorted().map { key in
            let count = triggers[key] ?? 0
            return "\(count) × \(key)"
        }.joined(separator: ", ")
    }
}
