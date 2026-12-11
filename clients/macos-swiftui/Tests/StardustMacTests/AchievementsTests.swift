import XCTest

@testable import StardustClient
@testable import StardustMac

/// Achievements dataset mapping (mirror of the core demo service)
/// and the tab-visibility gate.
@MainActor
final class AchievementsTests: XCTestCase {

    /// Two-item inline dataset exercising the mirror rules.
    private var sampleData: Data {
        Data("""
        [
          {
            "id": "blazeandcave:adventure/relic",
            "parent": "blazeandcave:adventure/root",
            "category": "adventure",
            "title_ru": "Реликвия",
            "title_en": "Relic EN",
            "description_en": "Dig it up",
            "frame": "goal",
            "tier": "goal",
            "icon_item": "minecraft:elytra",
            "hidden": null,
            "criteria_summary": {"count": 4, "triggers": {"minecraft:dig": 2}},
            "reward_items": [{"id": "minecraft:elytra", "count": 1}],
            "reward_xp": 50
          },
          {
            "id": "blazeandcave:end/secret",
            "category": "end",
            "title_key": "Secret Key",
            "description_key": "Shh",
            "tier": "hidden",
            "icon_item": "minecraft:dragon_egg",
            "criteria_summary": {"count": 1},
            "reward_items": [],
            "reward_xp": 0
          }
        ]
        """.utf8)
    }

    func testDatasetMappingMirrorsCoreRules() throws {
        let items = try XCTUnwrap(MockLauncherBackend.mapDataset(sampleData))
        XCTAssertEqual(items.count, 2)

        let relic = items[0]
        XCTAssertEqual(relic.title, "Реликвия", "RU title wins")
        XCTAssertEqual(relic.description, "Dig it up", "EN description falls back")
        XCTAssertEqual(relic.tier, "goal")
        XCTAssertEqual(relic.points, 2)
        XCTAssertEqual(relic.color, "#75E1FF")
        XCTAssertEqual(relic.icon, "compass", "category icon")
        XCTAssertEqual(relic.iconItem, "minecraft:elytra")
        XCTAssertEqual(relic.rewardText, "Элитра", "elytra reward text rule")
        XCTAssertEqual(relic.rewardItems, [AchievementRewardItem(id: "minecraft:elytra", count: 1)])
        XCTAssertEqual(relic.rewardXP, 50)
        XCTAssertEqual(relic.parent, "blazeandcave:adventure/root")
        XCTAssertEqual(relic.criteriaText, "2 × minecraft:dig")

        let secret = items[1]
        XCTAssertEqual(secret.title, "Secret Key", "key fallback")
        XCTAssertTrue(secret.hidden, "tier=hidden is effectively hidden")
        XCTAssertEqual(secret.points, 0)
        XCTAssertEqual(secret.color, "light_purple")
    }

    func testLockedProgressIsDeterministicHashShare() throws {
        let items = try XCTUnwrap(MockLauncherBackend.mapDataset(sampleData))
        for item in items {
            if item.locked, let total = item.progressTotal {
                let hash = MockLauncherBackend.fnv1a(item.id)
                XCTAssertEqual(item.progressCurrent, Int64(hash % UInt64(total)))
            }
            if !item.locked, let total = item.progressTotal {
                XCTAssertEqual(item.progressCurrent, total, "unlocked = full progress")
            }
        }
    }

    private func item(
        _ id: String, title: String, locked: Bool, hidden: Bool = false,
        progress: Int64? = nil, points: Int64? = nil
    ) -> Achievement {
        Achievement(
            id: id, title: title, description: "", icon: "star",
            locked: locked, hidden: hidden,
            progressCurrent: progress, progressTotal: progress == nil ? nil : 10,
            rewardText: "", category: "adventure", points: points)
    }

    func testVisibleDropsHiddenUnstartedKeepsStartedHidden() {
        let items = [
            item("a", title: "A", locked: true),
            item("b", title: "B", locked: true, hidden: true, progress: 0),
            item("c", title: "C", locked: true, hidden: true, progress: 3),
            item("d", title: "D", locked: false, hidden: true),
        ]
        XCTAssertEqual(AchievementsView.visible(items).map(\.id), ["a", "c", "d"])
    }

    func testSortModes() {
        let items = [
            item("a", title: "Бета", locked: true, points: 2),
            item("b", title: "Альфа", locked: false, points: 50),
            item("c", title: "Гамма", locked: true, points: 20),
        ]
        XCTAssertEqual(
            AchievementsView.applySort(items, mode: .category).map(\.id), ["a", "b", "c"])
        XCTAssertEqual(
            AchievementsView.applySort(items, mode: .tier).map(\.id), ["b", "c", "a"],
            "tier sorts by points descending")
        XCTAssertEqual(
            AchievementsView.applySort(items, mode: .name).map(\.id), ["b", "a", "c"],
            "name sorts A-Z (Cyrillic titles)")
        XCTAssertEqual(
            AchievementsView.applySort(items, mode: .unlockedFirst).map(\.id), ["b", "a", "c"],
            "unlocked first, then name")
    }

    func testTabVisibleInDemoEvenWhenSourceUnavailable() async {
        let app = AppState(backend: MockLauncherBackend(), isMock: true)
        app.achievementsResult = AchievementsResult(items: [], source: .unavailable)
        XCTAssertTrue(app.achievementsTabVisible, "mock demo always shows the tab")
    }

    func testTabHiddenLiveUntilServerSource() async {
        // A live-shaped backend (never demo) — the mock would mask the gate.
        let app = AppState(backend: GRPCLauncherBackend(), isMock: false)
        app.achievementsResult = AchievementsResult(
            items: [], source: .unavailable, unavailableReason: "achievements.server_not_updated")
        XCTAssertFalse(app.achievementsTabVisible, "live + unavailable hides the tab entirely")

        app.achievementsResult = AchievementsResult(items: [], source: .server)
        XCTAssertTrue(app.achievementsTabVisible, "server source shows the tab")
    }
}
