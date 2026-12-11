import StardustClient
import SwiftUI

extension HomeView {
    // MARK: - Variant 11: big cards

    /// Header and CTA, then two large essential-number cards.
    var bigCards: some View {
        VStack(alignment: .leading, spacing: 16) {
            header(iconSize: 48)
            primaryActionZone
            HStack(spacing: 14) {
                bigCard(
                    title: "Players",
                    value: app.serverPlayersText ?? "—",
                    subtitle: app.isMock
                        ? (app.serverPingText ?? app.serverUnavailableText ?? "—")
                        : "—"
                )
                bigCard(
                    title: "Mods",
                    value: app.isMock ? "\(app.enabledModCount)" : "—",
                    subtitle: app.isMock
                        ? String(localized: "\(app.mods.count) mods")
                        : "—"
                )
            }
        }
        .frame(maxWidth: 820, alignment: .leading)
    }

    func bigCard(title: String, value: String, subtitle: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.caption).foregroundStyle(.secondary)
            Text(value).font(.largeTitle.bold())
            Text(subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(18)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 16))
    }

    // MARK: - Variant 12: list first

    /// Compact CTA inside the header row; lists fill the rest.
    var listFirst: some View {
        VStack(alignment: .leading, spacing: 24) {
            HStack(spacing: 16) {
                appIcon(48)
                titleBlock
                Spacer()
                compactAction
            }
            Divider()
            section("Players Online") { playersList(limit: 8) }
            Divider()
            section("Mods") { modsList(limit: 8) }
        }
    }

    // MARK: - Variant 13: tiles + mods (2 refined)

    /// Useful tiles under the CTA, then a mods preview.
    var tilesPlusMods: some View {
        VStack(alignment: .leading, spacing: 18) {
            header(iconSize: 48)
            primaryActionZone
            usefulTiles
            section("Mods") { modsList(limit: 5) }
        }
        .frame(maxWidth: 760, alignment: .leading)
    }

    // MARK: - Variant 14: minimal + players strip (4 + players)

    /// Centered hero and CTA with a row of online-player chips.
    var minimalStrip: some View {
        VStack(spacing: 14) {
            appIcon(72)
            centeredTitle
            primaryActionZone
                .frame(maxWidth: 340)
            if app.isMock {
                HStack(spacing: 8) {
                    ForEach(app.server.playerList.prefix(6), id: \.self) { name in
                        HStack(spacing: 4) {
                            Image(systemName: "person.fill").font(.caption2)
                            Text(name).font(.caption)
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(.quaternary, in: Capsule())
                    }
                    if app.server.playerList.count > 6 {
                        Text(String(localized: "\(app.server.playerList.count - 6) more"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(.top, 4)
                Text(String(localized: "Enabled \(app.enabledModCount) of \(app.mods.count)"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else {
                emptyDataText
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 30)
    }

    // MARK: - Variant 15: two cards

    /// CTA on top, players and mods as twin list cards below.
    var twoCards: some View {
        VStack(alignment: .leading, spacing: 16) {
            header(iconSize: 48)
            primaryActionZone
            HStack(alignment: .top, spacing: 14) {
                cardPanel { section("Players Online") { playersList(limit: 5) } }
                cardPanel { section("Mods") { modsList(limit: 5) } }
            }
        }
        .frame(maxWidth: 860, alignment: .leading)
    }

    func cardPanel(@ViewBuilder content: () -> some View) -> some View {
        content()
            .padding(16)
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    // MARK: - Variants 16...18: centered hero + dense tappable lists

    /// Where the ping readout sits; the final placement is the user's call.
    enum PingPlacement {
        /// Caption line directly under the CTA.
        case statusLine
        /// Chip in the Players card header.
        case chip
        /// Caption in the hero block, under the build line.
        case heroCaption
    }
}
