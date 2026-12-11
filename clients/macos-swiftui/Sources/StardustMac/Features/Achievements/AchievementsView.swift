import StardustClient
import SwiftUI

/// User-selectable ordering inside each category section.
enum AchievementsSortMode: String, CaseIterable, Identifiable {
    case category
    case tier
    case name
    case unlockedFirst

    var id: String { rawValue }

    var title: String {
        switch self {
        case .category: String(localized: "By category")
        case .tier: String(localized: "By tier")
        case .name: String(localized: "Name A–Z")
        case .unlockedFirst: String(localized: "Unlocked first")
        }
    }
}

/// The Achievements tab (Games-app style): sections by category, each
/// row with a tier colour bar, title, description, tier/points line,
/// reward chips (XP + item rewards) and progress where partial.
/// Hidden achievements appear only once started. Tapping a row opens
/// the detail sheet. Visible only in demo or with server data (the
/// sidebar row itself is gated in `AppState.achievementsTabVisible`).
struct AchievementsView: View {
    @Environment(AppState.self) private var app
    @State private var selected: Achievement?
    @AppStorage("achievements.sort") private var sortRaw = AchievementsSortMode.category.rawValue

    private var sortMode: AchievementsSortMode {
        AchievementsSortMode(rawValue: sortRaw) ?? .category
    }

    /// Achievements to show: hidden ones only when started (never as
    /// silhouettes), started hidden ones render like regular rows
    /// with a Hidden marker.
    private var visibleItems: [Achievement] {
        guard let result = app.achievementsResult else { return [] }
        return Self.visible(result.items)
    }

    /// The hidden rule, shared with tests: drop hidden-unstarted.
    static func visible(_ items: [Achievement]) -> [Achievement] {
        items.filter { !$0.hidden || $0.hasStarted }
    }

    /// Applies the user's ordering within a section (sections stay
    /// grouped by category in dataset order).
    static func applySort(_ items: [Achievement], mode: AchievementsSortMode) -> [Achievement] {
        switch mode {
        case .category:
            items
        case .tier:
            items.sorted { lhs, rhs in
                let lp = lhs.points ?? 0
                let rp = rhs.points ?? 0
                return lp != rp ? lp > rp : lhs.title.localizedStandardCompare(rhs.title) == .orderedAscending
            }
        case .name:
            items.sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        case .unlockedFirst:
            items.sorted { lhs, rhs in
                if lhs.locked != rhs.locked { return !lhs.locked }
                return lhs.title.localizedStandardCompare(rhs.title) == .orderedAscending
            }
        }
    }

    /// Categories in first-seen order.
    private var categories: [String] {
        var seen: [String] = []
        for item in visibleItems where !seen.contains(item.category) {
            seen.append(item.category)
        }
        return seen
    }

    private var unlockedCount: Int { visibleItems.count(where: { !$0.locked }) }

    var body: some View {
        Group {
            if visibleItems.isEmpty {
                ContentUnavailableView(
                    "No achievements yet", systemImage: "trophy",
                    description: Text("Achievements will appear here once the server provides them."))
            } else {
                List {
                    ForEach(categories, id: \.self) { category in
                        Section {
                            ForEach(Self.applySort(
                                visibleItems.filter { $0.category == category }, mode: sortMode)) { item in
                                rowButton(item)
                            }
                        } header: {
                            Text(Self.categoryTitle(category))
                        }
                    }
                }
                .listStyle(.inset)
            }
        }
        .navigationTitle("Achievements")
        .toolbar {
            ToolbarItem(placement: .automatic) {
                Menu {
                    Picker("Sort", selection: $sortRaw) {
                        ForEach(AchievementsSortMode.allCases) { mode in
                            Text(mode.title).tag(mode.rawValue)
                        }
                    }
                    .pickerStyle(.inline)
                } label: {
                    Label("Sort", systemImage: "arrow.up.arrow.down")
                }
                .accessibilityIdentifier(AccessibilityID.achievementsSort)
                .help("Sort achievements")
            }
        }
        .safeAreaInset(edge: .bottom) {
            if !visibleItems.isEmpty {
                Text("\(unlockedCount) / \(visibleItems.count)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                    .background(.bar)
            }
        }
        .sheet(item: $selected) { item in
            AchievementsDetailView(item: item)
        }
    }

    @ViewBuilder
    private func rowButton(_ item: Achievement) -> some View {
        // The row identifier lives on the Button itself: on locked rows
        // the inner ProgressView otherwise absorbs the container id
        // (and the row id with it) during AX grouping.
        HStack(alignment: .top, spacing: 8) {
            Button { selected = item } label: {
                row(item)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier(AccessibilityID.achievementsRow(item.id))
            // The lock chip lives outside the button label: inside, AX
            // grouping merges it into the button's own element and its
            // identifier is lost.
            if item.locked {
                Label("Locked", systemImage: "lock.fill")
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color.secondary.opacity(0.15), in: Capsule())
                    .foregroundStyle(.secondary)
                    .padding(.top, 3)
                    .accessibilityIdentifier(AccessibilityID.achievementsLockedChip(item.id))
            }
        }
    }

    @ViewBuilder
    private func row(_ item: Achievement) -> some View {
        let accent = AchievementPresentation.tierColor(item.color)
        HStack(alignment: .top, spacing: 10) {
            RoundedRectangle(cornerRadius: 2)
                .fill(accent)
                .frame(width: 4)
                .accessibilityHidden(true)

            AchievementItemIcon(item: item, accent: accent, locked: item.locked)

            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    Text(item.title)
                        .font(.headline)
                        .foregroundStyle(item.locked ? .secondary : .primary)
                        .lineLimit(1)
                    Spacer(minLength: 8)
                    rewardChips(item)
                }
                Text(item.description)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                HStack(spacing: 8) {
                    Text(tierLine(item))
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(accent)
                    if let current = item.progressCurrent, let total = item.progressTotal, total > 0, item.locked {
                        Text("\(current) / \(total)")
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    if let unlockedAt = item.unlockedAt {
                        Text(unlockDateText(unlockedAt))
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                    }
                }
                if let current = item.progressCurrent, let total = item.progressTotal, total > 0, item.locked {
                    // Custom bar (not ProgressView): a progress control
                    // inside the button label absorbs the whole row's
                    // AX identity into one indicator element.
                    GeometryReader { proxy in
                        ZStack(alignment: .leading) {
                            Capsule().fill(Color.secondary.opacity(0.25))
                            Capsule().fill(accent)
                                .frame(width: proxy.size.width * CGFloat(Double(current) / Double(total)))
                        }
                    }
                    .frame(height: 5)
                    .accessibilityHidden(true)
                }
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
        .accessibilityElement(children: .contain)
    }

    /// XP chip plus one chip per item reward (symbol + name ×count).
    @ViewBuilder
    private func rewardChips(_ item: Achievement) -> some View {
        HStack(spacing: 6) {
            if let xp = item.rewardXP, xp > 0 {
                chipLabel(icon: "star.fill", text: "+\(xp) XP", tint: .orange)
            }
            ForEach(item.rewardItems.prefix(3), id: \.id) { reward in
                RewardItemChip(reward: reward)
            }
            if item.rewardItems.count > 3 {
                chipLabel(icon: "ellipsis", text: "+\(item.rewardItems.count - 3)", tint: .secondary)
            }
        }
    }

    private func chipLabel(icon: String, text: String, tint: Color) -> some View {
        Label(text, systemImage: icon)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(tint.opacity(0.15), in: Capsule())
            .foregroundStyle(tint)
            .lineLimit(1)
    }

    private func tierLine(_ item: Achievement) -> String {
        var line = AchievementPresentation.tierTitle(item.tier.isEmpty ? item.frame : item.tier)
        if let points = item.points {
            line += " · \(points) pts"
        }
        if item.hidden {
            // Only started hidden rows reach the list (see `visible`);
            // they render normally with this quiet marker.
            line += " · " + String(localized: "Hidden")
        }
        return line
    }

    /// "Unlocked Nov 1, 2026" from the ISO timestamp (date part only
    /// when parsing fails — never the raw payload).
    private func unlockDateText(_ iso: String) -> String {
        let formatter = ISO8601DateFormatter()
        guard let date = formatter.date(from: iso) else {
            return String(iso.prefix(10))
        }
        return String(localized: "Unlocked \(date.formatted(date: .abbreviated, time: .omitted))")
    }

    /// Localized category heading for a core slug.
    static func categoryTitle(_ slug: String) -> String {
        switch slug {
        case "story": String(localized: "Story")
        case "crafting": String(localized: "Crafting")
        case "farming": String(localized: "Farming")
        case "exploration": String(localized: "Exploration")
        case "nether": String(localized: "Nether")
        case "end": String(localized: "The End")
        case "adventure": String(localized: "Adventure")
        case "animal": String(localized: "Animal")
        case "bacap": String(localized: "Bacap")
        case "biomes": String(localized: "Biomes")
        case "building": String(localized: "Building")
        case "challenges": String(localized: "Challenges")
        case "enchanting": String(localized: "Enchanting")
        case "mining": String(localized: "Mining")
        case "monsters": String(localized: "Monsters")
        case "potion": String(localized: "Potion")
        case "redstone": String(localized: "Redstone")
        case "statistics": String(localized: "Statistics")
        case "technical": String(localized: "Technical")
        case "weaponry": String(localized: "Weaponry")
        default: slug.prefix(1).uppercased() + slug.dropFirst()
        }
    }
}
