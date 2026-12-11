import StardustClient
import SwiftUI

extension HomeView {

    /// Variant 6's centered hero and CTA, with the useful lists from
    /// variant 15 packed tightly side by side instead of number tiles.
    /// Tapping a card (or its "See All") opens the full list as a sheet.
    func denseLists(ping: PingPlacement) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(spacing: 8) {
                appIcon(52)
                centeredTitle
                if ping == .heroCaption, let pingText = app.serverPingText {
                    Text(pingText)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity)
            VStack(spacing: 6) {
                primaryActionZone
                    .frame(maxWidth: 440)
                if ping == .statusLine, let pingText = app.serverPingText {
                    Text(pingText)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity)
            HStack(alignment: .top, spacing: 12) {
                denseCard(
                    title: "Players Online", cardID: AccessibilityID.homePlayersCard, seeAllID: AccessibilityID.homeSeeAllPlayers, showsPingChip: ping == .chip,
                    onSeeAll: { detailSheet = .players },
                    rowPitch: 28, totalCount: app.server.playerList.count
                ) { fit in
                    VStack(alignment: .leading, spacing: 6) {
                        // No wrapping Button: its label grouping merges
                        // the rows' ids into one concatenated id.
                        playersList(limit: fit, includeMore: false)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                            .onTapGesture { if app.isMock { app.route = .server } else { detailSheet = .players } }
                        if app.server.playerList.count > fit {
                            Button { detailSheet = .players } label: {
                                Text(String(localized: "\(app.server.playerList.count - fit) more"))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                denseCard(
                    title: "Mods", cardID: AccessibilityID.homeModsCard, seeAllID: AccessibilityID.homeSeeAllMods, showsPingChip: false,
                    onSeeAll: { detailSheet = .mods },
                    rowPitch: 24, totalCount: app.isMock ? app.mods.count : app.liveMods.count
                ) { fit in
                    VStack(alignment: .leading, spacing: 6) {
                        if app.isMock {
                            // No wrapping Button (label grouping merges
                            // the rows' ids); tap gesture like live.
                            modsList(limit: fit, includeMore: false)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                                .onTapGesture { app.route = .build }
                        } else {
                            // Rows toggle mods; the rest of the card opens Build.
                            modsList(limit: fit, includeMore: false)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                                .onTapGesture { app.route = .build }
                        }
                        let total = app.isMock ? app.mods.count : app.liveMods.count
                        if total > fit {
                            Button { detailSheet = .mods } label: {
                                Text(String(localized: "\(total - fit) more"))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
        }
        .frame(maxWidth: 760, alignment: .leading)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .padding(28)
    }

    /// One list card: section header with a trailing "See All" action
    /// (opens the full-list sheet), dense rows below (tapping the rows
    /// navigates to the full screen).
    ///
    /// The card hugs its content — it never stretches into empty space.
    /// The row count derives from the height the window offers (every row
    /// that fits is shown, "+N more" only for the overflow), iterated to
    /// the fixed point of ``HomeListLayout`` so the hug height and the
    /// row count agree with each other.
    func denseCard<Content: View>(
        title: String,
        cardID: String,
        seeAllID: String,
        showsPingChip: Bool,
        onSeeAll: @escaping () -> Void,
        rowPitch: CGFloat,
        totalCount: Int,
        @ViewBuilder content: @escaping (Int) -> Content
    ) -> some View {
        GeometryReader { geo in
            let fit = HomeListLayout.stableFit(
                proposedCardHeight: geo.size.height, rowPitch: rowPitch, total: totalCount)
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    // The card id sits on the title leaf: a container id
                    // cascades onto (and overwrites) child ids such as
                    // the See All button's.
                    Text(title).font(.headline)
                        .accessibilityIdentifier(cardID)
                    Spacer()
                    if showsPingChip, let pingText = app.serverPingText {
                        Text(pingText)
                            .font(.caption)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(.quaternary, in: Capsule())
                    }
                    Button("See All", action: onSeeAll)
                        .buttonStyle(.plain)
                        .accessibilityIdentifier(seeAllID)
                        .foregroundStyle(.tint)
                }
                content(fit)
            }
            .padding(16)
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
            .frame(
                width: geo.size.width,
                height: HomeListLayout.cardOverhead
                    + HomeListLayout.listHeight(fit: fit, total: totalCount, rowPitch: rowPitch),
                alignment: .topLeading
            )
        }
    }

    // MARK: - Variants 19...21: v2 home (research patterns)

    /// The v2 home: header row, full-width CTA, then the dense
    /// Players/Mods cards from variant 16 directly below.
    /// `ping` selects where the ping readout lives; the user picks the final.
    func v2Home(ping: PingPlacement) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 14) {
                appIcon(48)
                VStack(alignment: .leading, spacing: 3) {
                    titleBlock
                    if ping == .heroCaption, let pingText = app.serverPingText {
                        Text(pingText)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer()
            }
            primaryActionZone
            if ping == .statusLine, let pingText = app.serverPingText {
                Text(pingText)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .center)
            }
            HStack(alignment: .top, spacing: 12) {
                denseCard(
                    title: "Players Online", cardID: AccessibilityID.homePlayersCard, seeAllID: AccessibilityID.homeSeeAllPlayers, showsPingChip: ping == .chip,
                    onSeeAll: { detailSheet = .players },
                    rowPitch: 28, totalCount: app.server.playerList.count
                ) { fit in
                    VStack(alignment: .leading, spacing: 6) {
                        // No wrapping Button: its label grouping merges
                        // the rows' ids into one concatenated id.
                        playersList(limit: fit, includeMore: false)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                            .onTapGesture { if app.isMock { app.route = .server } else { detailSheet = .players } }
                        if app.server.playerList.count > fit {
                            Button { detailSheet = .players } label: {
                                Text(String(localized: "\(app.server.playerList.count - fit) more"))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                denseCard(
                    title: "Mods", cardID: AccessibilityID.homeModsCard, seeAllID: AccessibilityID.homeSeeAllMods, showsPingChip: false,
                    onSeeAll: { detailSheet = .mods },
                    rowPitch: 24, totalCount: app.isMock ? app.mods.count : app.liveMods.count
                ) { fit in
                    VStack(alignment: .leading, spacing: 6) {
                        if app.isMock {
                            // No wrapping Button (label grouping merges
                            // the rows' ids); tap gesture like live.
                            modsList(limit: fit, includeMore: false)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                                .onTapGesture { app.route = .build }
                        } else {
                            // Rows toggle mods; the rest of the card opens Build.
                            modsList(limit: fit, includeMore: false)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                                .onTapGesture { app.route = .build }
                        }
                        let total = app.isMock ? app.mods.count : app.liveMods.count
                        if total > fit {
                            Button { detailSheet = .mods } label: {
                                Text(String(localized: "\(total - fit) more"))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
            LatestNewsRow()
        }
        .frame(maxWidth: 760, alignment: .leading)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .padding(28)
    }

    /// One-line server summary, mirroring the Server screen's format:
    /// the honest endpoint message on faults, present-fields-only
    /// otherwise, never fabricated numbers.
    var statusLine: String {
        if let message = app.serverUnavailableText { return message }
        return app.server.summaryLine ?? "—"
    }
}
