import AppKit
import StardustClient
import SwiftUI

/// The server rating, the same four boards as on the site.
struct RatingView: View {
    @Environment(AppState.self) private var app
    @State private var board = ServerRating.Board.playtime
    @State private var rating: ServerRating?
    @State private var error: String?
    @State private var reload = 0

    var body: some View {
        VStack(spacing: 0) {
            Picker("Board", selection: $board) {
                ForEach(ServerRating.Board.allCases) { Text(title($0)).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(maxWidth: 520)
            .padding(12)
            .accessibilityIdentifier(AccessibilityID.ratingBoard)
            if rating?.stale == true {
                Text("The site is not answering; showing the last known rating.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            content.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .task(id: reload) { await load() }
    }

    @ViewBuilder
    private var content: some View {
        if let rating {
            let entries = rating.boards[board] ?? []
            if entries.isEmpty {
                ContentUnavailableView("Not enough data yet", systemImage: "chart.bar")
            } else {
                List(entries) { entry in
                    HStack(spacing: 12) {
                        Text(verbatim: "\(entry.rank)")
                            .font(.headline.monospacedDigit())
                            .foregroundStyle(entry.rank <= 3 ? Color.accentColor : Color.secondary)
                            .frame(width: 28, alignment: .trailing)
                        PlayerAvatarView(username: entry.username)
                        Text(entry.username)
                        Spacer()
                        Text(ServerRating.format(entry.value, on: board))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    }
                    .padding(.vertical, 2)
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier(AccessibilityID.ratingRow(entry.username))
                }
            }
        } else if let error {
            ContentUnavailableView {
                Label("Rating unavailable", systemImage: "chart.bar")
            } description: {
                Text(error)
            } actions: {
                Button("Retry") { reload += 1 }
            }
        } else {
            ProgressView("Loading rating…")
        }
    }

    private func title(_ board: ServerRating.Board) -> String {
        switch board {
        case .playtime: String(localized: "Play time")
        case .deaths: String(localized: "Deaths")
        case .blocksMined: String(localized: "Blocks mined")
        case .distance: String(localized: "Distance")
        }
    }

    private func load() async {
        error = nil
        do {
            rating = try await app.backend.serverRating()
        } catch {
            self.error = AppState.humanErrorText(error)
        }
    }
}

/// A player's head from the site, relayed by the core.
private struct PlayerAvatarView: View {
    @Environment(AppState.self) private var app
    let username: String
    @State private var image: NSImage?

    var body: some View {
        Group {
            if let image {
                Image(nsImage: image).resizable().interpolation(.none)
            } else {
                RoundedRectangle(cornerRadius: 4).fill(.quaternary)
            }
        }
        .frame(width: 28, height: 28)
        .clipShape(RoundedRectangle(cornerRadius: 4))
        .accessibilityHidden(true)
        .task(id: username) {
            // A missing head keeps the placeholder.
            let png = try? await app.backend.playerAvatar(username: username)
            image = png.flatMap(NSImage.init(data:))
        }
    }
}
