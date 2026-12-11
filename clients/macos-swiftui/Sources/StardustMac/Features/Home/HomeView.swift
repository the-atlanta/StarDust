import AppKit
import StardustClient
import SwiftUI

/// Pure layout math for the home list cards: how many rows fit a height,
/// and how tall the card is for a given row count (cards hug content).
///
/// Rows are pitched `rowPitch` apart with 6 pt spacing, so `fit` rows take
/// `fit * rowPitch - 6` points; a truncated "+N more" line adds 23 pt.
/// These two functions are fixed-point consistent: re-measuring a card at
/// its computed height yields the same row count.
enum HomeListLayout {
    /// Card chrome: vertical padding (32) + header row (22) + spacing (10).
    static let cardOverhead: CGFloat = 64

    /// Rows that fit `availableHeight` (the list area only) at `rowPitch`.
    ///
    /// When not everything fits, space for the "+N more" line is reserved,
    /// so the count drops by the rows that no longer fit.
    static func visibleCount(availableHeight: CGFloat, rowPitch: CGFloat, total: Int) -> Int {
        guard total > 0, rowPitch > 6, availableHeight > 0 else { return 0 }
        let fitsAll = Int((availableHeight + 6) / rowPitch)
        if fitsAll >= total { return total }
        let withMore = Int((availableHeight - 17) / rowPitch)
        return max(0, min(withMore, total - 1))
    }

    /// The stable row count for a card offered `proposedCardHeight`:
    /// iterate fit → hug height → fit until both agree (3 rounds max,
    /// the pair is a fixed point by construction).
    static func stableFit(proposedCardHeight: CGFloat, rowPitch: CGFloat, total: Int) -> Int {
        var fit = visibleCount(
            availableHeight: max(0, proposedCardHeight - cardOverhead),
            rowPitch: rowPitch, total: total)
        for _ in 0..<3 {
            let next = visibleCount(
                availableHeight: listHeight(fit: fit, total: total, rowPitch: rowPitch),
                rowPitch: rowPitch, total: total)
            if next == fit { break }
            fit = next
        }
        return fit
    }

    /// Height of the list area for `fit` visible rows.
    static func listHeight(fit: Int, total: Int, rowPitch: CGFloat) -> CGFloat {
        if fit <= 0 { return total == 0 ? 17 : 0 }
        var height = CGFloat(fit) * rowPitch - 6
        if fit < total { height += 23 }
        return height
    }
}

/// The landing screen: build identity, the primary launch action and status.
///
/// Five layouts exist so the home screen can be compared side by side;
/// the active one comes from `STARDUST_HOME_VARIANT` / `--home-variant=N`
/// (see ``AppEnvironment``). All variants render the same real data —
/// server and news sections only appear in mock mode, where that data is
/// not fabricated.
struct HomeView: View {
    @Environment(AppState.self) var app

    /// Presents the progress sheet.
    func openProgressWindow() {
        app.activeSheet = .progress
    }
    /// The expanded list sheet (variants 16...18), if presented.
    @State var detailSheet: HomeDetail?
    /// Whether the contextual home tip was dismissed.
    @AppStorage("tips.home.seen") var homeTipSeen = false
    /// Whether the paged tip collection sheet is presented.
    @State var showTipCollection = false

    var body: some View {
        Group {
        if let error = app.coreError {
            CoreDownSplashView(message: error)
        } else {
            switch app.homeVariant {
            case 2: ScrollView { dashboard.padding(28) }
            case 3: ScrollView { editorial.padding(28) }
            case 4: minimal
            case 5: ScrollView { media.padding(28) }
            case 6: ScrollView { centerDashboard.padding(28) }
            case 7: ScrollView { minimalMods.padding(28) }
            case 8: ScrollView { splitDashboard.padding(28) }
            case 9: ScrollView { editorialUseful.padding(28) }
            case 10: minimalStats
            case 11: ScrollView { bigCards.padding(28) }
            case 12: ScrollView { listFirst.padding(28) }
            case 13: ScrollView { tilesPlusMods.padding(28) }
            case 14: minimalStrip
            case 15: ScrollView { twoCards.padding(28) }
            case 16: GeometryReader { geo in ScrollView { denseLists(ping: .statusLine).frame(minHeight: geo.size.height) } }
            case 17: GeometryReader { geo in ScrollView { denseLists(ping: .chip).frame(minHeight: geo.size.height) } }
            case 18: GeometryReader { geo in ScrollView { denseLists(ping: .heroCaption).frame(minHeight: geo.size.height) } }
            case 19: GeometryReader { geo in ScrollView { v2Home(ping: .statusLine).frame(minHeight: geo.size.height) } }
            case 20: GeometryReader { geo in ScrollView { v2Home(ping: .chip).frame(minHeight: geo.size.height) } }
            case 21: GeometryReader { geo in ScrollView { v2Home(ping: .heroCaption).frame(minHeight: geo.size.height) } }
            default: ScrollView { hero.padding(28) }
            }
        }
        }
        .sheet(item: $detailSheet) { detail in
            switch detail {
            case .mods: ModsDetailSheet()
            case .players: PlayersDetailSheet()
            }
        }
        .sheet(isPresented: $showTipCollection) {
            TipCollectionSheet()
        }
        .overlay(alignment: .topTrailing) {
            if !homeTipSeen {
                TipCardView(
                    title: String(localized: "One-click play"),
                    text: String(localized: "The big button on Home installs or launches your build. Keyboard shortcut: Command-Return."),
                    onShowAll: { showTipCollection = true },
                    onDismiss: { homeTipSeen = true }
                )
                .frame(width: 340)
                .padding(16)
            }
        }
        .onAppear {
            if detailSheet == nil {
                detailSheet = app.homeSheet == "players" ? .players : (app.homeSheet == "mods" ? .mods : nil)
            }
        }
    }

    // MARK: - Shared pieces

    /// The app icon at the requested size (decorative for VoiceOver).
    /// The original Stardust logo (Assets.xcassets/ServerLogo, copied
    /// byte-for-byte from old_source/launcher/public/stardust-logo.svg) —
    /// used everywhere the brand appears, not the generic app icon.
    func appIcon(_ size: CGFloat) -> some View {
        Image("ServerLogo")
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }

    /// Build name plus the Minecraft/loader line.
    @ViewBuilder
    var titleBlock: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(app.launchBuild?.name ?? "Stardust")
                .font(.title2.bold())
            if let build = app.launchBuild {
                Text("Minecraft \(build.minecraft) · \(build.loader)")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
        }
    }

    /// The header row: icon, name and version line.
    func header(iconSize: CGFloat) -> some View {
        HStack(spacing: 16) {
            appIcon(iconSize)
            titleBlock
            Spacer()
        }
    }

    /// The primary action zone: progress while busy, the big CTA when a
    /// build is known, an honest note while the core has no build API,
    /// and a spinner only until the first connection resolves.
    @ViewBuilder
    var primaryActionZone: some View {
        VStack(alignment: .leading, spacing: 12) {
            if app.launchState.isBusy {
                progressLine
            } else if let build = app.launchBuild {
                if case .failed(let reason) = app.launchState {
                    Text(reason).foregroundStyle(.secondary)
                }
                if app.isBanned {
                    Label("Server access is restricted", systemImage: "hand.raised")
                        .foregroundStyle(.secondary)
                }
                Button {
                    if build.running { app.stop() }
                    else if build.installed {
                        if app.play() != nil { openProgressWindow() }
                    } else if app.install() != nil {
                        openProgressWindow()
                    }
                } label: {
                    Label(primaryActionTitle(for: build), systemImage: primaryActionIcon(for: build))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .accessibilityIdentifier(
                    build.running ? AccessibilityID.homeStop
                        : build.installed ? AccessibilityID.homePlay : AccessibilityID.homeInstall)
                .disabled(app.isBanned && build.installed && !build.running)
            } else if app.coreVersion != nil {
                Text("Build management is not connected yet.")
                    .foregroundStyle(.secondary)
            } else {
                ProgressView("Connecting to the core…")
            }
        }
    }

    /// Core identity and connection rows.
    @ViewBuilder
    var coreRows: some View {
        if let version = app.coreVersion {
            LabeledContent("Core", value: version.core)
            LabeledContent("Protocol", value: version.protocolVersion)
            LabeledContent("Connection", value: String(localized: "Connected"))
        } else {
            LabeledContent("Connection", value: String(localized: "Not connected"))
        }
    }

    /// Build version and install/launch status rows.
    @ViewBuilder
    var buildRows: some View {
        if let build = app.launchBuild {
            LabeledContent("Build Version", value: build.version)
            LabeledContent("Status", value: status(of: build))
        }
    }

    func status(of build: LauncherBuild) -> String {
        if build.running { return String(localized: "Game is running") }
        return build.installed ? String(localized: "Installed") : String(localized: "Not installed")
    }

    /// Human label for a core operation phase string; unknown phases
    /// are humanized (prefix dropped, underscores spaced) rather than hidden.
    static func phaseLabel(_ phase: String) -> String {
        switch phase {
        case "sync.fetching_manifest": return String(localized: "Fetching build manifest…")
        case "sync.planning": return String(localized: "Planning download…")
        case "sync.downloading": return String(localized: "Downloading files…")
        case "sync.done": return String(localized: "Done")
        case "launch.checking_env": return String(localized: "Checking environment…")
        case "launch.starting_process": return String(localized: "Starting game…")
        case "launch.running": return String(localized: "Running")
        default:
            let tail = phase.split(separator: ".").last.map(String.init) ?? phase
            let spaced = tail.replacingOccurrences(of: "_", with: " ")
            return spaced.prefix(1).uppercased() + spaced.dropFirst()
        }
    }

    /// The thin progress line of a hidden sheet; clicking reopens it.
    var progressLine: some View {
        Button { openProgressWindow() } label: {
            VStack(alignment: .leading, spacing: 6) {
                Text(compactBusyText)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                ProgressView(value: min(max(app.launchProgress?.fraction ?? 0, 0), 1))
                    .progressViewStyle(.linear)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(AccessibilityID.homeShowProgress)
        .help("Show progress")
    }

    /// One-line busy status for the compact Home row.
    var compactBusyText: String {
        if let progress = app.launchProgress {
            var text = Self.phaseLabel(progress.phase)
            if progress.fraction > 0 {
                text += " · \(Int(progress.fraction * 100))%"
            }
            if let downloaded = progress.downloadedBytes {
                text += " · \(downloaded / 1_048_576) MB"
            }
            return text
        }
        return progressLabel
    }

    var progressLabel: String {
        switch app.launchState {
        case .downloading: String(localized: "Installing the build…")
        case .launching: String(localized: "Launching the game…")
        default: String(localized: "Stopping the game…")
        }
    }

    func primaryActionTitle(for build: LauncherBuild) -> String {
        if build.running { return String(localized: "Stop") }
        return build.installed ? String(localized: "Play") : String(localized: "Install")
    }

    func primaryActionIcon(for build: LauncherBuild) -> String {
        if build.running { return "stop.fill" }
        return build.installed ? "play.fill" : "arrow.down.circle"
    }

}
