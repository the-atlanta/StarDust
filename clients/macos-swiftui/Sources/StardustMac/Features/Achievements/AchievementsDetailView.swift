import StardustClient
import SwiftUI

/// Detail sheet for one achievement: large icon, full description,
/// tier with colour and points, category, parent, criteria, progress,
/// the full reward list (XP separately, then every item) and the
/// unlock date when open.
struct AchievementsDetailView: View {
    @Environment(\.dismiss) private var dismiss
    let item: Achievement

    private var accent: Color { AchievementPresentation.tierColor(item.color) }

    var body: some View {
        VStack(spacing: 14) {
            Image(systemName: AchievementPresentation.icon(for: item))
                .font(.system(size: 34))
                .foregroundStyle(accent)
                .frame(width: 72, height: 72)
                .background(accent.opacity(0.18), in: Circle())
                .accessibilityHidden(true)

            VStack(spacing: 6) {
                Text(item.title)
                    .font(.title2.bold())
                    .multilineTextAlignment(.center)
                    .accessibilityIdentifier(AccessibilityID.achievementsDetailTitle)
                Text(item.description)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .accessibilityIdentifier(AccessibilityID.achievementsDetailDescription)
            }

            Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 6) {
                if !item.tier.isEmpty || item.points != nil {
                    GridRow {
                        Text("Tier").foregroundStyle(.secondary)
                        tierValue
                            .accessibilityIdentifier(AccessibilityID.achievementsDetailTier)
                    }
                }
                GridRow {
                    Text("Category").foregroundStyle(.secondary)
                    Text(AchievementsView.categoryTitle(item.category))
                        .accessibilityIdentifier(AccessibilityID.achievementsDetailCategory)
                }
                if let parent = item.parent, !parent.isEmpty {
                    GridRow {
                        Text("Parent").foregroundStyle(.secondary)
                        Text(AchievementPresentation.itemName(parent))
                            .accessibilityIdentifier(AccessibilityID.achievementsDetailParent)
                    }
                }
                if let criteria = item.criteriaText, !criteria.isEmpty {
                    GridRow {
                        Text("Criteria").foregroundStyle(.secondary)
                        Text(criteria)
                            .accessibilityIdentifier(AccessibilityID.achievementsDetailCriteria)
                    }
                }
                if let unlockedAt = item.unlockedAt {
                    GridRow {
                        Text("Unlocked").foregroundStyle(.secondary)
                        Text(unlockDateText(unlockedAt))
                            .accessibilityIdentifier(AccessibilityID.achievementsDetailUnlocked)
                    }
                }
            }
            .font(.callout)

            if let current = item.progressCurrent, let total = item.progressTotal, total > 0, item.locked {
                VStack(spacing: 4) {
                    ProgressView(value: Double(current), total: Double(total))
                        .tint(accent)
                    Text("\(current) / \(total)")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                .accessibilityIdentifier(AccessibilityID.achievementsDetailProgress)
            }

            rewardsSection

            Button("Close") { dismiss() }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier(AccessibilityID.achievementsDetailClose)
        }
        .padding(24)
        .frame(width: 440)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(AccessibilityID.achievementsDetailWindow)
    }

    @ViewBuilder
    private var tierValue: some View {
        HStack(spacing: 6) {
            Circle().fill(accent).frame(width: 10, height: 10)
            Text(AchievementPresentation.tierTitle(item.tier.isEmpty ? item.frame : item.tier))
                .foregroundStyle(accent)
            if let points = item.points {
                Text("· \(points) pts").foregroundStyle(.secondary)
            }
        }
    }

    /// Full reward list: XP on its own line, then every item reward.
    @ViewBuilder
    private var rewardsSection: some View {
        let hasRewards = (item.rewardXP ?? 0) > 0 || !item.rewardItems.isEmpty || !item.rewardText.isEmpty
        if hasRewards {
            VStack(alignment: .leading, spacing: 6) {
                Text("Rewards")
                    .font(.headline)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let xp = item.rewardXP, xp > 0 {
                    rewardRow(icon: "star.fill", tint: .orange, text: "+\(xp) XP")
                }
                ForEach(item.rewardItems, id: \.id) { reward in
                    rewardRow(
                        icon: AchievementPresentation.itemSymbol(reward.id) ?? "gift",
                        tint: .primary,
                        text: "\(AchievementPresentation.itemName(reward.id)) ×\(reward.count)")
                        .accessibilityIdentifier(AccessibilityID.achievementsDetailReward(reward.id))
                }
                if item.rewardItems.isEmpty, (item.rewardXP ?? 0) == 0, !item.rewardText.isEmpty {
                    rewardRow(icon: "gift", tint: .primary, text: item.rewardText)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func rewardRow(icon: String, tint: Color, text: String) -> some View {
        Label(text, systemImage: icon)
            .font(.callout.weight(.medium))
            .foregroundStyle(tint)
    }

    private func unlockDateText(_ iso: String) -> String {
        let formatter = ISO8601DateFormatter()
        guard let date = formatter.date(from: iso) else {
            return String(iso.prefix(10))
        }
        return date.formatted(date: .abbreviated, time: .omitted)
    }
}
