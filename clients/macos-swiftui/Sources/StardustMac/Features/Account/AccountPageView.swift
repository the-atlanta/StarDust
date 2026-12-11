import StardustClient
import SwiftUI

/// The account page: who the player is on the server. The wardrobe opens
/// from here; account management lives in Settings.
struct AccountPageView: View {
    @Environment(AppState.self) private var app
    @State private var store = AccountStore()

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HStack(alignment: .top, spacing: 24) {
                    VStack(spacing: 10) {
                        PlayerModelView(emptyAction: { app.activeSheet = .skin })
                            .frame(width: 240, height: 320)
                        Button("Wardrobe…", systemImage: "tshirt") { app.activeSheet = .skin }
                            .accessibilityIdentifier(AccessibilityID.accountWardrobe)
                    }
                    identity
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                stats
            }
            .padding(28)
            .frame(maxWidth: 760, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .task(id: app.account.username) { await store.load(app) }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(AccessibilityID.accountPage)
        .accessibilityLabel(Text("Account"))
    }

    @ViewBuilder
    private var identity: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let profile = store.profile {
                NameStyleCard(store: store, profile: profile)
                if let reason = profile.banReason {
                    Label(reason.isEmpty ? String(localized: "Server access is restricted.") : reason,
                          systemImage: "exclamationmark.octagon")
                        .foregroundStyle(.red)
                }
                if let coins = profile.coins {
                    Label("Coins: \(coins)", systemImage: "circle.circle")
                }
            } else {
                Text(app.account.username).font(.system(.title, design: .monospaced, weight: .bold))
                if let error = store.error {
                    Text(error).foregroundStyle(.secondary)
                    Button("Retry") { Task { await store.load(app) } }
                } else {
                    ProgressView().controlSize(.small)
                }
            }
            HStack {
                SettingsLink { Label("Manage Account…", systemImage: "gearshape") }
                    .simultaneousGesture(TapGesture().onEnded {
                        UserDefaults.standard.set(SettingsPane.account.rawValue, forKey: "settings.selectedPane")
                    })
                Button("Sign out", systemImage: "rectangle.portrait.and.arrow.right") {
                    Task { await app.signOut() }
                }
                .accessibilityIdentifier(AccessibilityID.accountSignOut)
            }
        }
    }

    /// Personal figures: the rating tables, with the server's own playtime
    /// when the player is not in the table. Nothing is shown without data.
    @ViewBuilder
    private var stats: some View {
        let boards = ServerRating.Board.allCases.filter {
            store.ranks[$0] != nil || ($0 == .playtime && store.profile?.playtimeSeconds != nil)
        }
        if !boards.isEmpty {
            Text("On the server").font(.headline)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 10)], spacing: 10) {
                ForEach(boards) { stat($0) }
            }
        }
    }

    private func stat(_ board: ServerRating.Board) -> some View {
        let entry = store.ranks[board]
        let value = entry?.value ?? UInt64(max(store.profile?.playtimeSeconds ?? 0, 0))
        let title: String = switch board {
        case .playtime: String(localized: "played")
        case .deaths: String(localized: "deaths")
        case .blocksMined: String(localized: "blocks mined")
        case .distance: String(localized: "travelled")
        }
        return VStack(alignment: .leading, spacing: 2) {
            Text(ServerRating.format(value, on: board)).font(.title2.bold())
            Text(entry.map { "\(title) · #\($0.rank)" } ?? title)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 10))
        .accessibilityElement(children: .combine)
    }
}
