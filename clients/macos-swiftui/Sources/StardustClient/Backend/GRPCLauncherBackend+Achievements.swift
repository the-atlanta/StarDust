import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// Achievements (`AchievementsService`): demo fixtures from a core in
/// demo mode, real data once the server/mod ships it, or an honest
/// unavailable source before that.
extension GRPCLauncherBackend {

    /// All achievements, with the source the data came from.
    public func achievements() async throws -> AchievementsResult {
        try await withClient(rpc: "achievements.get") { client, options in
            let response = try await Stardust_Core_V1_AchievementsService.Client(wrapping: client)
                .getAchievements(request: .init(message: .init()), options: options)
            return Self.mapAchievements(response)
        }
    }

    // MARK: - Mapping (exposed to tests)

    static func mapAchievements(_ dto: Stardust_Core_V1_AchievementsResponse) -> AchievementsResult {
        let source: AchievementsSource
        switch dto.source {
        case .demo: source = .demo
        case .server: source = .server
        case .unavailable: source = .unavailable
        default: source = dto.items.isEmpty ? .unavailable : .server
        }
        return AchievementsResult(
            items: dto.items.map(mapAchievement),
            source: source,
            unavailableReason: dto.unavailableReason)
    }

    static func mapAchievement(_ dto: Stardust_Core_V1_AchievementItem) -> Achievement {
        Achievement(
            id: dto.id,
            title: dto.title,
            description: dto.description_p,
            icon: dto.icon,
            locked: dto.locked,
            hidden: dto.hidden,
            progressCurrent: dto.hasProgressCurrent ? dto.progressCurrent : nil,
            progressTotal: dto.hasProgressTotal ? dto.progressTotal : nil,
            rewardText: dto.rewardText,
            category: dto.category,
            unlockedAt: dto.hasUnlockedAt ? dto.unlockedAt : nil,
            tier: dto.tier,
            frame: dto.frame,
            points: dto.hasPoints ? dto.points : nil,
            color: dto.color,
            iconItem: dto.iconItem,
            rewardXP: dto.hasRewardXp ? dto.rewardXp : nil,
            rewardItems: dto.rewardItems.map { AchievementRewardItem(id: $0.id, count: $0.count) })
    }
}
