import SwiftUI

/// Which home list is expanded into a modal sheet.
enum HomeDetail: Identifiable {
    /// The full mod list.
    case mods
    /// The full online-player list.
    case players

    var id: String {
        switch self {
        case .mods: "mods"
        case .players: "players"
        }
    }
}

/// The full mod list, opened from a home-screen card.
struct ModsDetailSheet: View {
    @Environment(AppState.self) private var app
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if app.isMock {
                    List(app.mods) { mod in
                        Button {
                            app.toggle(modID: mod.id)
                        } label: {
                            HStack(spacing: 10) {
                                Image(systemName: mod.isEnabled ? "checkmark.circle.fill" : "circle")
                                    .foregroundStyle(mod.isEnabled ? Color.primary : Color.secondary)
                                    .accessibilityHidden(true)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(mod.name)
                                    Text(mod.summary)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Spacer()
                                if let profile = mod.profile {
                                    Text(profile.title)
                                        .font(.caption)
                                        .foregroundStyle(.tertiary)
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier(AccessibilityID.homeModRow(mod.name))
                        .accessibilityLabel(Text(mod.name))
                        .accessibilityValue(Text(mod.isEnabled ? String(localized: "Enabled") : String(localized: "Disabled")))
                    }
                } else if !app.liveMods.isEmpty {
                    // Live rows toggle optional mods through the core.
                    List(app.liveMods) { LiveModRow(mod: $0) }
                } else {
                    Text(verbatim: "—")
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .navigationTitle("Mods")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .frame(minWidth: 480, minHeight: 520)
    }
}

/// The full online-player list, opened from a home-screen card.
struct PlayersDetailSheet: View {
    @Environment(AppState.self) private var app
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if let message = app.playersEmptyText {
                    ContentUnavailableView(message, systemImage: "person.2.slash")
                } else {
                    List(app.server.playerList, id: \.self) { name in
                        HStack(spacing: 10) {
                            PlayerHead(name: name, size: 26)
                            Text(name)
                        }
                        .accessibilityIdentifier(AccessibilityID.homePlayerRow(name))
                    }
                }
            }
            .task { await app.fetchServerStatus(announce: false) }
            .navigationTitle("Players Online")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .frame(minWidth: 480, minHeight: 520)
    }
}
