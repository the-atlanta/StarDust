import AppKit
import StardustClient
import SwiftUI

/// Achievement row icon: the real item texture from the core asset
/// service when available, SF Symbol fallback otherwise.
struct AchievementItemIcon: View {
    @Environment(AppState.self) private var app
    let item: Achievement
    let accent: Color
    let locked: Bool
    @State private var pngData: Data?

    var body: some View {
        Group {
            if let pngData, let image = NSImage(data: pngData) {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFit()
            } else {
                Image(systemName: AchievementPresentation.icon(for: item))
                    .font(.title3)
            }
        }
        .foregroundStyle(locked ? .secondary : accent)
        .frame(width: 34, height: 34)
        .background(accent.opacity(locked ? 0.08 : 0.18), in: Circle())
        .accessibilityHidden(true)
        .task(id: item.iconItem) { await load() }
    }

    private func load() async {
        guard !item.iconItem.isEmpty else { return }
        let version = app.launchBuild?.minecraft ?? ""
        pngData = try? await app.backend.itemIcon(version: version, itemID: item.iconItem)
    }
}

/// One reward chip: core item texture (or SF fallback) + name ×count.
struct RewardItemChip: View {
    @Environment(AppState.self) private var app
    let reward: AchievementRewardItem
    @State private var pngData: Data?

    var body: some View {
        HStack(spacing: 4) {
            if let pngData, let image = NSImage(data: pngData) {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 14, height: 14)
            } else {
                Image(systemName: AchievementPresentation.itemSymbol(reward.id) ?? "gift")
            }
            Text("\(AchievementPresentation.itemName(reward.id)) ×\(reward.count)")
        }
        .font(.caption2.weight(.semibold))
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .background(Color.primary.opacity(0.12), in: Capsule())
        .foregroundStyle(.primary)
        .lineLimit(1)
        .task(id: reward.id) {
            let version = app.launchBuild?.minecraft ?? ""
            pngData = try? await app.backend.itemIcon(version: version, itemID: reward.id)
        }
    }
}
