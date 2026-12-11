import StardustClient
import SwiftUI

extension HomeView {
    // MARK: - Useful blocks (variants 6...15)
    //
    // Mods and players are the useful slots from the old launcher's home
    // screen. The core API does not provide them yet, so they render the
    // mock models in demo mode and an honest empty state in live mode.

    /// Shown where live data is not provided by the core yet.
    var emptyDataText: some View {
        Text(verbatim: "—")
            .foregroundStyle(.secondary)
    }

    /// A preview list of mods with their enabled state.
    @ViewBuilder
    func modsList(limit: Int, includeMore: Bool = true) -> some View {
        if app.isMock {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(app.mods.prefix(limit)) { mod in
                    HStack(spacing: 8) {
                        // Row identity for AX automation; label stays the
                        // native name text, value carries enabled state.
                        Image(systemName: mod.isEnabled ? "checkmark.circle.fill" : "circle")
                            .foregroundStyle(.secondary)
                            .accessibilityHidden(true)
                        Text(mod.name)
                        Spacer(minLength: 8)
                        Text(mod.summary)
                            .font(.caption)
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                    }
                    .accessibilityIdentifier(AccessibilityID.homeModRow(mod.name))
                    .accessibilityValue(mod.isEnabled ? String(localized: "Enabled") : String(localized: "Disabled"))
                }
                if includeMore, app.mods.count > limit {
                    Text(String(localized: "\(app.mods.count - limit) more"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        } else if !app.liveMods.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(app.liveMods.prefix(limit)) { LiveModRow(mod: $0) }
                if includeMore, app.liveMods.count > limit {
                    Text(String(localized: "\(app.liveMods.count - limit) more"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        } else {
            emptyDataText
        }
    }

    /// A preview list of players currently online.
    @ViewBuilder
    func playersList(limit: Int, includeMore: Bool = true) -> some View {
        if let message = app.playersEmptyText {
            Text(message)
                .font(.caption)
                .foregroundStyle(.secondary)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(app.server.playerList.prefix(limit), id: \.self) { name in
                    HStack(spacing: 8) {
                        PlayerHead(name: name, size: 22)
                        Text(name)
                    }
                    .accessibilityIdentifier(AccessibilityID.homePlayerRow(name))
                }
                if includeMore, app.server.playerList.count > limit {
                    Text(String(localized: "\(app.server.playerList.count - limit) more"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    /// Useful status tiles: mods, players, ping and install state.
    var usefulTiles: some View {
        LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 12) {
            tile("Mods", app.isMock ? "\(app.enabledModCount)/\(app.mods.count)" : nil)
            tile("Players", app.serverPlayersText)
            tile("Ping", app.serverPingText)
            tile("Status", app.launchBuild.map { status(of: $0) })
        }
    }

    /// Centered build title for the centered layouts.
    @ViewBuilder
    var centeredTitle: some View {
        VStack(spacing: 4) {
            Text(app.launchBuild?.name ?? "Stardust")
                .font(.title.bold())
                .multilineTextAlignment(.center)
            if let build = app.launchBuild {
                Text("Minecraft \(build.minecraft) · \(build.loader)")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
        }
    }

    /// The primary action in a compact width (header rows).
    @ViewBuilder
    var compactAction: some View {
        if app.launchState.isBusy {
            ProgressView().controlSize(.small)
        } else if let build = app.launchBuild {
            Button {
                if build.running { app.stop() }
                else if build.installed {
                    if app.play() != nil { openProgressWindow() }
                } else if app.install() != nil {
                    openProgressWindow()
                }
            } label: {
                Label(primaryActionTitle(for: build), systemImage: primaryActionIcon(for: build))
            }
            .buttonStyle(.borderedProminent)
            .accessibilityIdentifier(
                build.running ? AccessibilityID.homeStop
                    : build.installed ? AccessibilityID.homePlay : AccessibilityID.homeInstall)
            .disabled(app.isBanned && build.installed && !build.running)
        } else if app.coreVersion != nil {
            Text("Build management is not connected yet.")
                .foregroundStyle(.secondary)
        } else {
            ProgressView().controlSize(.small)
        }
    }

    // MARK: - Variant 6: centered dashboard (2 + 4)

    /// Minimal centered hero on top, useful tiles below.
    var centerDashboard: some View {
        VStack(alignment: .leading, spacing: 18) {
            VStack(spacing: 12) {
                appIcon(64)
                centeredTitle
            }
            .frame(maxWidth: .infinity)
            primaryActionZone
                .frame(maxWidth: 440)
                .frame(maxWidth: .infinity, alignment: .center)
            usefulTiles
        }
        .frame(maxWidth: 680, alignment: .leading)
        .frame(maxWidth: .infinity)
    }

    // MARK: - Variant 7: minimal hero + lists (4 + mods)

    /// Centered hero and CTA, then mods and players lists.
    var minimalMods: some View {
        VStack(alignment: .leading, spacing: 20) {
            VStack(spacing: 12) {
                appIcon(56)
                centeredTitle
            }
            .frame(maxWidth: .infinity)
            primaryActionZone
                .frame(maxWidth: 340)
                .frame(maxWidth: .infinity, alignment: .center)
            Divider()
            section("Mods") { modsList(limit: 5) }
            section("Players Online") { playersList(limit: 4) }
        }
        .frame(maxWidth: 560, alignment: .leading)
        .frame(maxWidth: .infinity)
    }

    // MARK: - Variant 8: split dashboard

    /// Hero and players on the left, a tinted mods panel on the right.
    var splitDashboard: some View {
        HStack(alignment: .top, spacing: 20) {
            VStack(alignment: .leading, spacing: 18) {
                header(iconSize: 48)
                primaryActionZone
                section("Players Online") { playersList(limit: 5) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            VStack(alignment: .leading, spacing: 12) {
                section("Mods") { modsList(limit: 7) }
            }
            .padding(16)
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
            .frame(width: 300, alignment: .leading)
        }
        .frame(maxWidth: 920, alignment: .leading)
    }

    // MARK: - Variant 9: editorial, useful only

    /// Full-width sections of players and mods, nothing technical.
    var editorialUseful: some View {
        VStack(alignment: .leading, spacing: 24) {
            header(iconSize: 48)
            primaryActionZone
            Divider()
            section("Players Online") {
                playersList(limit: 6)
                if app.isMock {
                    LabeledContent("Status", value: statusLine)
                }
            }
            Divider()
            section("Mods") { modsList(limit: 6) }
        }
    }

    // MARK: - Variant 10: minimal + inline stats (4 + dashboard)

    /// Centered hero, CTA, then three inline stats.
    var minimalStats: some View {
        VStack(spacing: 16) {
            appIcon(72)
            centeredTitle
            primaryActionZone
                .frame(maxWidth: 340)
            HStack(spacing: 36) {
                statMini(value: app.isMock ? "\(app.enabledModCount)/\(app.mods.count)" : "—", label: "Mods")
                statMini(value: app.serverPlayersText ?? "—", label: "Players")
                statMini(value: app.serverPingText ?? "—", label: "Ping")
            }
            .padding(.top, 6)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 40)
    }

    func statMini(value: String, label: String) -> some View {
        VStack(spacing: 2) {
            Text(value).font(.headline)
            Text(label).font(.caption).foregroundStyle(.secondary)
        }
    }
}
