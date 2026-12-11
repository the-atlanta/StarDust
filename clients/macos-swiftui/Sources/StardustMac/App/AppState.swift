import Observation
import StardustClient
import SwiftUI

/// The observable view state of the launcher.
/// Owns navigation/state/demo models; core-owned data goes through `LauncherBackend`.
/// Views stay thin and bind with `@Bindable`.
@MainActor
@Observable
final class AppState {
    /// The backend the app talks to.
    let backend: any LauncherBackend
    /// Whether the app runs against ``MockLauncherBackend``.
    let isMock: Bool

    // MARK: Navigation

    /// The selected area of the main window.
    var route: Route = .home {
        didSet {
            if route != oldValue {
                ClientLogStore.shared.append(
                    source: .launcher, level: .info, target: "app",
                    message: "route -> \(route.rawValue)")
            }
        }
    }
    /// The modal sheet presented by the main window, if any.
    var activeSheet: AppSheet?

    // MARK: Core

    /// The build reported by the core, when available.
    var launchBuild: LauncherBuild?
    /// The core version, when connected.
    var coreVersion: CoreVersion?
    /// The connection error, when connecting failed.
    var coreError: String?
    /// The settings stored by the core.
    var coreSettings: LauncherSettings?
    /// The settings error, when loading or saving failed.
    var settingsError: String?
    /// Design-switch state (Settings ▸ Interface): request in flight.
    var designSwitchBusy = false
    /// Core refused an unforced switch as unsafe; UI must offer force.
    var designSwitchNeedsForce = false

    /// Where the user is in the launch flow (loading → welcome → login → main).
    var flowPhase: FlowPhase = .loading
    /// Whether a core connection attempt is currently running.
    var isConnecting = false

    /// Advances the flow once connecting finished, based on persisted flags.
    ///
    /// - Parameters:
    ///   - completedOnboarding: Whether the welcome screen was seen before.
    ///   - signedIn: Whether a sign-in already happened in an earlier run.
    func advanceFlow(completedOnboarding: Bool, signedIn: Bool) {
        guard flowPhase == .loading, !isConnecting else { return }
        flowPhase = completedOnboarding ? (signedIn ? .main : .login) : .welcome
    }

    /// Leaves the welcome screen for the sign-in gate.
    func completeWelcome() {
        flowPhase = .login
    }

    /// Enters the main interface after a successful sign-in.
    func completeLogin() {
        flowPhase = .main
    }

    /// The current install, launch or stop operation.
    var launchState: LaunchState = .idle
    /// Live progress of the running install/launch operation, if any.
    var launchProgress: OperationProgress?
    /// The running operation, if any.
    var launchTask: Task<Void, Never>?
    /// Whether ``connect()`` already reached the core.
    var didConnect = false

    // MARK: Demo models (replaced by core APIs)

    /// The signed-in account.
    var account = SampleData.account
    /// Bumped after a skin change so avatars and the model are redrawn.
    var skinRevision = 0
    /// Status polls missed in a row.
    @ObservationIgnored var serverFailures = 0
    /// The managed build.
    var build = SampleData.build
    /// The installed mods.
    var mods = SampleData.mods
    var liveMods: [ModChoice] = []
    /// The selected mod profile.
    var selectedProfile: ModProfile = .performance
    /// The available shaders.
    var shaders = SampleData.shaders
    /// The available resource packs.
    var resourcePacks = SampleData.resourcePacks
    /// The published news posts.
    var news = SampleData.news
    /// The Stardust server status.
    var server = SampleData.server
    /// The draft (admin) test server status, demo mode only.
    var testServer = SampleData.testServer
    /// Availability of the server-data endpoint (403 vs silent vs 200).
    var serverEndpointState: ServerEndpointState = .available
    /// The mock endpoint scenario selected at launch (demo mode only).
    let mockServerMode: MockServerMode
    /// Silent-endpoint retries so far; the mock answers on the second.
    var silentRetryCount = 0
    /// The server/build variant currently selected.
    var selectedServerKind: ServerKind = .public

    /// Whether this account may switch to the test (admin) server.
    ///
    /// Mirrors the old launcher's gate (`Role::Admin` / `isAdmin`): only
    /// administrator accounts see the selector at all. Until the core
    /// exposes account access this stays demo-only — live mode never
    /// fabricates access, so the selector stays hidden there.
    var hasTestServerAccess: Bool { isMock && account.isAdmin }

    /// The status of the currently selected server variant.
    var activeServer: ServerStatus {
        selectedServerKind == .test && hasTestServerAccess ? testServer : server
    }
    /// The recorded crash reports.
    var crashes = SampleData.crashes

    /// Whether a launcher update is available (demo until the update service exists).
    var updateAvailable = true
    /// The version of the available update.
    var updateVersion = "0.4.10"

    /// A transient confirmation shown at the bottom of the window.
    var toastMessage: ToastMessage?

    /// Which home-screen layout (1...21) the home screen shows.
    ///
    /// Selected at process start (see ``AppEnvironment``) so the variants
    /// can be compared without rebuilding; tests keep the default.
    let homeVariant: Int

    /// Which Regex control design (1...5) the log toolbar shows.
    let regexVariant: Int

    /// Which core-down splash design (1...5) shows when the core is
    /// unreachable; 3 is the permanent default.
    let coreDownVariant: Int

    /// A home detail sheet to present at launch (`mods`/`players`), if any.
    let homeSheet: String?

    /// Creates the app state.
    ///
    /// - Parameters:
    ///   - backend: The backend that serves core data.
    ///   - isMock: Whether `backend` is the mock.
    ///   - homeVariant: The home layout variant, 1...21.
    ///   - homeSheet: A detail sheet to open at launch, if requested.
    ///   - regexVariant: The Regex control design, 1...5.
    ///   - mockNoAdmin: Demo accounts lose administrator access (screenshots
    ///     of the no-access UI). Ignored outside mock mode.
    ///   - mockServerMode: Demo endpoint scenario (403 / silent / partial
    ///     payload). Ignored outside mock mode.
    init(
        backend: any LauncherBackend, isMock: Bool, homeVariant: Int = 20,
        homeSheet: String? = nil, regexVariant: Int = 3, mockNoAdmin: Bool = false,
        mockServerMode: MockServerMode = .available,
        coreDownVariant: Int = 3
    ) {
        self.backend = backend
        self.isMock = isMock
        self.homeVariant = homeVariant
        self.homeSheet = homeSheet
        self.regexVariant = regexVariant
        self.mockServerMode = mockServerMode
        self.coreDownVariant = (1...5).contains(coreDownVariant) ? coreDownVariant : 3
        // Live data only: never show the sample server or its players.
        if !isMock { server = .empty }
        if isMock, mockNoAdmin {
            var plain = SampleData.account
            plain.isAdmin = false
            account = plain
        }
        if isMock {
            switch mockServerMode {
            case .available:
                break
            case .forbidden:
                serverEndpointState = .forbidden
                server = .empty
                testServer = .empty
            case .silent:
                serverEndpointState = .unreachable
                server = .empty
                testServer = .empty
            case .partial:
                server = SampleData.partialServer
                var partialTest = SampleData.partialServer
                partialTest.players = ["Nikki", "Kai"]
                partialTest.pingMs = 12
                testServer = partialTest
            }
        }
    }

    // MARK: Connection

    /// Stores the animations preference in the core.
    func updateAnimations(_ enabled: Bool) {
        coreSettings = nil
        Task {
            do {
                coreSettings = try await backend.updateSettings(.init(animations: enabled))
                settingsError = nil
            } catch {
                settingsError = Self.humanErrorText(error)
            }
        }
    }

    // MARK: Derived state

    /// Enabled mods that declare a conflict with another enabled mod.
    var activeConflicts: [(ModItem, ModItem)] {
        var result: [(ModItem, ModItem)] = []
        let enabled = mods.filter(\.isEnabled)
        for mod in enabled {
            for other in enabled where other.id != mod.id {
                if mod.conflictsWith.contains(other.name) {
                    let pair = (mod.name, other.name)
                    let exists = result.contains {
                        ($0.0.name, $0.1.name) == pair || ($0.0.name, $0.1.name) == (pair.1, pair.0)
                    }
                    if !exists { result.append((mod, other)) }
                }
            }
        }
        return result
    }

    /// Non-fatal warnings to show before/along a launch — never a refusal.
    ///
    /// Live mode displays the core's snapshot warnings verbatim. Demo mode
    /// derives them from the mock choices: every enabled conflict pair
    /// (e.g. Voxy + Distant Horizons) yields one warning line.
    var launchWarnings: [String] {
        if isMock {
            return activeConflicts.map { pair in
                String(
                    localized: "Incompatible mods: \(pair.0.name) and \(pair.1.name) — the launch may be unstable.")
            }
        }
        return launchBuild?.warnings ?? []
    }

    /// How many mods are enabled.
    var enabledModCount: Int { mods.filter(\.isEnabled).count }

    /// How many news posts are unread.
    var unreadNewsCount: Int { news.filter { !$0.isRead }.count }

    /// Whether the account is banned.
    var isBanned: Bool { account.banReason != nil }

    /// Demo data active: mock backend or core demo_mode. Drives the demo gate + subtitle.
    var isDemoMode: Bool { backend.isDemoMode || coreVersion?.demoMode == true }

    /// The achievements payload, once fetched (nil until then).
    var achievementsResult: AchievementsResult?

    /// Core's last safe-to-stop verdict (nil = unknown).
    var coreSafeToStop: Bool?

    /// A hung/unsafe core was detected: the UI offers a force reload
    /// toast (the supervisor never kills an unsafe core on its own).
    var forceReloadOffer = false

    /// Force-reload toast floating (slides to panel after ~2.5s).
    var forceReloadToastVisible = false
    /// Generation token for the float-expiry task (AppState-owned).
    var forceReloadGeneration = 0

    /// Current probe attempt inside this connect cycle (1...3,
    /// 0 when idle) — shown on the connecting splash.
    var connectAttempt = 0

    /// Cumulative probe attempts this session (log line only).
    var totalConnectAttempts = 0

    /// Brief "Connected (attempt N of 3)" flash before Home appears.
    var connectSuccessMessage: String?

    /// connecting Cancel: probe loop stops after in-flight attempt.
    var connectCancelRequested = false

    /// Core session as last fetched (nil = none yet).
    var session: SessionInfo?

    /// Human-readable auth failure for the sign-in gate.
    var authError: String?

    /// Whether a register/login operation is in flight.
    var authBusy = false

    /// Live status line for the Telegram sign-in flow.
    var telegramStatus: String?

    /// Notifications inbox (newest first, cap 20, session-lived).
    var notifications: [AppNotification] = []

    /// Unread notification count (bell badge); cleared on panel open.
    var unreadNotificationCount = 0

    /// Last log-ingest outcome for the dev dump ("—" until first upload).
    var logIngestState = "—"

    /// The Achievements tab is visible only with demo data or real
    /// server data — a live core without server achievements yet
    /// (.unavailable) hides the tab entirely, never greyed out.
    var achievementsTabVisible: Bool {
        isDemoMode || achievementsResult?.source == .server
    }

    /// The honest endpoint message in mock mode, or nil when data flows.
    var serverUnavailableText: String? {
        guard isMock else { return nil }
        return serverEndpointState.unavailableText
    }

    /// "8/20" from the fields actually sent, nil when players are absent.
    var serverPlayersText: String? {
        guard serverUnavailableText == nil, let players = server.players else { return nil }
        if let maxPlayers = server.maxPlayers {
            return "\(players.count)/\(maxPlayers)"
        }
        return "\(players.count)"
    }

    /// "42 ms" when ping was sent, nil otherwise (never a fake zero).
    var serverPingText: String? {
        guard serverUnavailableText == nil, let pingMs = server.pingMs else { return nil }
        return "\(pingMs) ms"
    }

    // MARK: Support

}
