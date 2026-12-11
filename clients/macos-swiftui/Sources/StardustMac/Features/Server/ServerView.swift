import SwiftUI

/// The server screen: live status and the online player list.
/// The server address is intentionally never shown.
///
/// Endpoint states drive the whole page: 403 (disabled in the admin
/// panel) and a silent endpoint show an honest message with no numbers;
/// a 200 renders only the metric fields that were actually sent — when
/// everything is switched off, the metrics block disappears entirely and
/// only the header (logo + name) remains.
struct ServerView: View {
    @Environment(AppState.self) private var app

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                if app.hasTestServerAccess {
                    serverSelector
                }
                endpointContent
            }
            .padding()
        }
        .toolbar {
            ToolbarItem {
                Button {
                    Task { await app.refreshServerData() }
                } label: {
                    Label("Refresh", systemImage: "arrow.clockwise")
                }
                .accessibilityIdentifier(AccessibilityID.serverRefresh)
                .help("Check the server status again")
            }
        }
    }

    /// What sits under the header, per endpoint state.
    @ViewBuilder
    private var endpointContent: some View {
        switch app.serverEndpointState {
        case .forbidden:
            // No numbers, no actions that would lie about missing data.
            Label(String(localized: "Server data unavailable"), systemImage: "exclamationmark.circle")
                .foregroundStyle(.secondary)
        case .unreachable:
            VStack(alignment: .leading, spacing: 12) {
                Label(String(localized: "No connection to the server"), systemImage: "wifi.slash")
                    .foregroundStyle(.secondary)
                Button("Retry", systemImage: "arrow.clockwise") {
                    Task { await app.refreshServerData() }
                }
                .accessibilityIdentifier(AccessibilityID.serverRetry)
                .buttonStyle(.bordered)
            }
        case .available:
            availableContent
        }
    }

    /// The 200 state: actions, then only the sections whose data arrived.
    @ViewBuilder
    private var availableContent: some View {
        actions
        if app.activeServer.hasAnyMetrics {
            Divider().padding(.vertical, 8)
            status
        }
        if app.activeServer.players != nil {
            Divider().padding(.vertical, 8)
            players
        }
    }

    private var header: some View {
        HStack(alignment: .center, spacing: 12) {
            // The original Stardust logo (Assets.xcassets/ServerLogo),
            // copied from old_source/launcher/public/stardust-logo.svg.
            Image("ServerLogo")
                .resizable()
                .scaledToFit()
                .frame(width: 52, height: 52)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 6) {
                Text("Server")
                    .font(.title2)
                    .bold()
                if let subtitle {
                    Text(subtitle)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
            }
            Spacer()
        }
    }

    /// Header subtitle: the endpoint message on faults, otherwise the
    /// one-line summary of whichever fields arrived.
    private var subtitle: String? {
        if let message = app.serverEndpointState.unavailableText {
            return message
        }
        return app.activeServer.summaryLine
    }

    /// Public vs test (admin) server. Rendered only for accounts with
    /// administrator access — everyone else never sees it (not disabled).
    private var serverSelector: some View {
        Picker("Server", selection: Binding(
            get: { app.selectedServerKind },
            set: { app.select(serverKind: $0) }
        )) {
            ForEach(ServerKind.allCases) { kind in
                Text(kind.title).tag(kind)
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .accessibilityIdentifier(AccessibilityID.serverSelector)
        .frame(maxWidth: 320)
    }

    private var actions: some View {
        HStack(spacing: 12) {
            Button("Open Map", systemImage: "map") {
                app.route = .map
            }
            .accessibilityIdentifier(AccessibilityID.serverOpenMap)
        }
        .buttonStyle(.bordered)
    }

    /// Only the rows whose values arrived; absent metrics leave no gap.
    private var status: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Status").font(.headline)
            if let players = app.activeServer.players {
                if let maxPlayers = app.activeServer.maxPlayers {
                    LabeledContent("Players", value: "\(players.count) / \(maxPlayers)")
                } else {
                    LabeledContent("Players", value: "\(players.count)")
                }
            }
            if let pingMs = app.activeServer.pingMs {
                LabeledContent("Ping", value: "\(pingMs) ms")
            }
            if let tps = app.activeServer.tps {
                LabeledContent("TPS", value: tps.formatted(.number.precision(.fractionLength(1))))
            }
            if let mspt = app.activeServer.mspt {
                LabeledContent("MSPT", value: mspt.formatted(.number.precision(.fractionLength(1))) + " ms")
            }
            if let rssMB = app.activeServer.rssMB {
                LabeledContent("RSS", value: "\(Int(rssMB.rounded())) MB")
            }
            if let uptime = app.activeServer.uptime {
                LabeledContent("Uptime", value: uptime)
            }
        }
    }

    private var players: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Players Online").font(.headline)
            ForEach(app.activeServer.playerList, id: \.self) { player in
                HStack(spacing: 8) {
                    HeadView(
                        skin: app.isMock ? SkinTextures.mockSkin(seed: SkinTextures.seed(forName: player)) : nil,
                        name: player,
                        size: 24
                    )
                    Text(player)
                    Spacer()
                }
                .padding(.vertical, 1)
            }
        }
    }
}
