import StardustClient
import SwiftUI

/// The games-library screen, modeled on the Apple Games app's Library tab:
/// an Achievements banner, a "Your Games" list with Play pills, and a
/// filter menu (≡) with sort radio, toggles, an active-filter chip and a
/// single-headline empty state. Demo data only (mock-gated by the router).
struct LibraryView: View {
    @Environment(AppState.self) private var app
    @State private var search = ""
    @State private var onlyInstalled = false
    @State private var sortByName = false
    @AppStorage("tips.library.seen") private var tipSeen = false

    /// The library entries (the managed build, when the core/mocked it).
    private var entries: [LauncherBuild] {
        [app.launchBuild].compactMap { $0 }
    }

    /// Entries after search, filter and sort.
    private var filtered: [LauncherBuild] {
        Self.filtered(entries: entries, search: search, onlyInstalled: onlyInstalled, sortByName: sortByName)
    }

    /// Whether any filter is active (drives the Games-style filter chip).
    private var filterActive: Bool {
        onlyInstalled || !search.isEmpty
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                achievementsBanner
                if !tipSeen {
                    TipCardView(
                        title: String(localized: "Find your builds faster"),
                        text: String(localized: "Use the filter menu to show only installed builds, or search by name."),
                        onDismiss: { tipSeen = true }
                    )
                }
                header
                if filtered.isEmpty {
                    ContentUnavailableView(
                        "No Games",
                        systemImage: "gamecontroller",
                        description: Text("You currently have no games that match this criteria.")
                    )
                    .frame(maxWidth: .infinity)
                    .padding(.top, 40)
                } else {
                    VStack(spacing: 10) {
                        ForEach(filtered, id: \.name) { build in
                            row(build)
                        }
                    }
                }
            }
            .frame(maxWidth: 760, alignment: .leading)
            .padding(28)
        }
        .searchable(text: $search, placement: .toolbar, prompt: Text("Search games"))
    }

    /// Achievements counter derived from profile statistics (mock demo).
    private var achievementsCompleted: Int {
        app.enabledModCount + (app.launchBuild?.installed == true ? 1 : 0)
    }

    private var achievementsBanner: some View {
        HStack(spacing: 12) {
            Image(systemName: "trophy.fill")
                .font(.title3)
                .foregroundStyle(.tint)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text("Achievements")
                    .font(.headline)
                Text(String(localized: "\(achievementsCompleted) Completed"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
        }
        .padding(16)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
        .accessibilityElement(children: .combine)
    }

    private var header: some View {
        HStack(spacing: 10) {
            Text("Your Games")
                .font(.title3.bold())
            Text(String(localized: "\(filtered.count) Total"))
                .font(.caption)
                .foregroundStyle(.secondary)
            Spacer()
            if filterActive {
                Button {
                    onlyInstalled = false
                    search = ""
                } label: {
                    HStack(spacing: 4) {
                        Text(String(localized: "Only Installed"))
                        Image(systemName: "xmark.circle.fill")
                            .accessibilityHidden(true)
                    }
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(.quaternary, in: Capsule())
                }
                .buttonStyle(.plain)
                .help("Clear Filter")
                .accessibilityLabel(Text("Clear Filter"))
            } else {
                filterMenu
            }
        }
    }

    /// The ≡ filter menu (Games pattern): sort radio + filter toggles.
    private var filterMenu: some View {
        Menu {
            Section("Sort") {
                Button {
                    sortByName = false
                } label: {
                    if !sortByName { Label("Recent Games", systemImage: "checkmark") }
                    else { Text("Recent Games") }
                }
                Button {
                    sortByName = true
                } label: {
                    if sortByName { Label("Name (A–Z)", systemImage: "checkmark") }
                    else { Text("Name (A–Z)") }
                }
            }
            Section("Filter") {
                Toggle("Only Installed", isOn: $onlyInstalled)
                if filterActive {
                    Divider()
                    Button("Clear Filter") {
                        onlyInstalled = false
                        search = ""
                    }
                }
            }
        } label: {
            Image(systemName: "line.3.horizontal")
                .font(.caption.weight(.semibold))
                .frame(width: 28, height: 28)
                .background(.quaternary, in: Circle())
        }
        .menuIndicator(.hidden)
        .help("Filter")
        .accessibilityLabel(Text("Filter"))
    }

    private func row(_ build: LauncherBuild) -> some View {
        HStack(spacing: 14) {
            RoundedRectangle(cornerRadius: 10)
                .fill(.quaternary)
                .frame(width: 48, height: 48)
                .overlay {
                    Image(systemName: "shippingbox.fill")
                        .foregroundStyle(.secondary)
                }
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(build.name)
                    .font(.callout.weight(.semibold))
                    .lineLimit(1)
                Text("\(build.minecraft) · \(build.loader) · \(build.installed ? String(localized: "Installed") : String(localized: "Not installed"))")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer()
            Button(build.installed ? String(localized: "Play") : String(localized: "Install")) {
                if build.installed { app.play() } else { app.install() }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
            .disabled(app.launchState.isBusy || app.launchBuild?.running == true)
        }
        .padding(14)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
        .onTapGesture { app.route = .build }
        .accessibilityElement(children: .contain)
    }

    /// Filters and sorts library entries (pure, unit-tested).
    static func filtered(
        entries: [LauncherBuild],
        search: String,
        onlyInstalled: Bool,
        sortByName: Bool
    ) -> [LauncherBuild] {
        var result = entries
        if onlyInstalled {
            result = result.filter(\.installed)
        }
        if !search.isEmpty {
            result = result.filter {
                $0.name.localizedCaseInsensitiveContains(search)
                    || $0.minecraft.localizedCaseInsensitiveContains(search)
                    || $0.loader.localizedCaseInsensitiveContains(search)
            }
        }
        if sortByName {
            result.sort { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        }
        return result
    }
}
