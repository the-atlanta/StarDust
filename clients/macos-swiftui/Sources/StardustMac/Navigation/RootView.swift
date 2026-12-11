import SwiftUI

/// The main window: a sidebar of top-level areas and the selected screen.
struct RootView: View {
    @Environment(AppState.self) private var app
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        @Bindable var app = app

        Group {
            if app.route == .logs, app.coreError != nil {
                // Debug log from the core-down state: full-width Logs,
                // Back in the toolbar (no sidebar, no duplicate title).
                LogsView()
                    .navigationTitle("Logs")
                    .toolbar {
                        ToolbarItem(placement: .navigation) {
                            Button { app.route = .home } label: {
                                Label("Back", systemImage: "chevron.left")
                            }
                            .accessibilityIdentifier(AccessibilityID.logsBack)
                        }
                        ToolbarItem(placement: .primaryAction) {
                            NotificationsBell()
                        }
                    }
                    .overlay(alignment: .topTrailing) { toast }
            } else if app.route != .logs, app.coreError != nil || (app.isConnecting && app.coreVersion == nil) {
                // Core-down/connecting state: the sidebar is useless
                // (every section needs the core) — the window is the
                // splash alone, full width. No half-rendered Home
                // flashes while connecting; the main UI appears in
                // one transition once connected. Logs remain one
                // button away (the splash's debug-log action).
                Group {
                    if app.isConnecting && app.coreVersion == nil {
                        CoreDownConnectingView()
                    } else if let error = app.coreError {
                        CoreDownSplashView(message: error)
                    }
                }
                .toolbar {
                    ToolbarItem(placement: .primaryAction) {
                        NotificationsBell()
                    }
                    ToolbarItem(placement: .primaryAction) {
                        SettingsLink {
                            Image(systemName: "gearshape")
                                .accessibilityLabel(Text("Settings…"))
                        }
                        .accessibilityIdentifier(AccessibilityID.settingsGear)
                        .help("Settings…")
                    }
                }
                .overlay(alignment: .topTrailing) { toast }
            } else {
                NavigationSplitView {
                    sidebar
                } detail: {
                    detail
                        .navigationTitle(app.route.title)
                        .navigationSubtitle(app.isDemoMode ? String(localized: "Demo mode") : "")
                        .toolbar { toolbar }
                        .overlay(alignment: .topTrailing) { toast }
                }
            }
        }
        // The split view must report a sane size to the window: without an
        // explicit minimum + ideal size it sizes the window to the
        // sidebar's ideal width (~100 pt), the detail column collapses,
        // and the resize negotiation loops forever (~100% CPU, beachball).
        .frame(minWidth: 900, idealWidth: 1000, minHeight: 440, idealHeight: 700)
        .background(WindowFitView())
        .animation(animationsEnabled ? .snappy(duration: 0.2) : nil, value: app.toastMessage)
        .sheet(item: $app.activeSheet) { sheet in
            sheetView(sheet)
        }
    }

    /// The sidebar selection binding.
    ///
    /// The setter ignores assignments that do not change the route: AppKit
    /// reports the current selection back through KVO after every SwiftUI
    /// flush, and `@Observable` invalidates observers even for an equal
    /// value. Without this guard the sidebar selection and the view graph
    /// drive each other in an endless update loop (~100% CPU in Release).
    private var routeSelection: Binding<Route> {
        Binding(
            get: { app.route },
            set: { newRoute in
                if app.route != newRoute { app.route = newRoute }
            }
        )
    }

    /// Whether interface animations should run: the system Reduce Motion
    /// setting and the core preference both have to allow them.
    private var animationsEnabled: Bool {
        !reduceMotion && app.coreSettings?.animations != false
    }

    private var sidebar: some View {
        List(selection: routeSelection) {
            Section("Stardust") {
                ForEach(sidebarRoutes) { route in
                    Label(route.title, systemImage: route.icon)
                        .tag(route)
                        .accessibilityIdentifier(
                            route == .achievements
                                ? AccessibilityID.achievementsTab
                                : AccessibilityID.sidebarRow(route.rawValue))
                }
            }
        }
        .listStyle(.sidebar)
        // The account footer, as in the App Store.
        .safeAreaInset(edge: .bottom, spacing: 0) {
            SidebarAccountRow(selection: routeSelection)
        }
        .task { await app.pollServerStatus() }
    }

    /// Sidebar routes: the fixed set, plus Achievements only while
    /// its tab is visible (demo or server data; see AppState).
    private var sidebarRoutes: [Route] {
        Route.sidebar + (app.achievementsTabVisible ? [.achievements] : [])
    }

    // The demo subtitle is the native navigation subtitle directly
    // under the page title (tight, above the content divider), shown
    // only while demo data is active. The Settings window has no
    // navigation subtitle, so its caption carries `demo.subtitle`.

    @ViewBuilder
    private var detail: some View {
        switch app.route {
        case .home: HomeView()
        case .build:
            if app.isMock { BuildView() } else { LiveBuildView() }
        case .server: mockOnly { ServerView() }
        case .news: NewsView()
        case .logs: LogsView()
        case .map: MapView()
        case .library: mockOnly { LibraryView() }
        case .account: AccountPageView()
        case .achievements: AchievementsView()
        case .rating: RatingView()
        }
    }

    /// Shows a screen only in demo mode, or explains the missing core API.
    @ViewBuilder
    private func mockOnly(@ViewBuilder content: () -> some View) -> some View {
        if app.isMock {
            content()
        } else {
            ContentUnavailableView {
                Label("Not available yet", systemImage: app.route.icon)
            } description: {
                Text("This section has no core API yet.")
            }
        }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .primaryAction) {
            NotificationsBell()
        }
        ToolbarItem(placement: .primaryAction) {
            Menu {
                if app.isMock {
                    Button("Server", systemImage: "server.rack") { app.route = .server }
                    Divider()
                }
                Button("Account", systemImage: "person.crop.circle") { app.route = .account }
                if app.isMock {
                    Button("Crash History") { app.activeSheet = .crashHistory }
                }
            } label: {
                Label("More Sections", systemImage: "ellipsis.circle")
            }
            .accessibilityIdentifier(AccessibilityID.toolbarMore)
            .help("More sections")
        }
        ToolbarItem(placement: .primaryAction) {
            SettingsLink {
                Image(systemName: "gearshape")
                    .accessibilityLabel(Text("Settings…"))
            }
            .accessibilityIdentifier(AccessibilityID.settingsGear)
            .help("Settings…")
        }
    }

    /// Notification panel: stacked cards in the top-trailing corner
    /// (below the toolbar), so they never cover interactive controls
    /// at the bottom (e.g. the Logs filter bar). Info toasts expire
    /// on their own; the force-reload offer waits for the user.
    @ViewBuilder
    private var toast: some View {
        VStack(alignment: .trailing, spacing: 10) {
            if app.forceReloadOffer, app.forceReloadToastVisible {
                forceReloadToast
            }
            if let toast = app.toastMessage {
                ToastView(toast: toast) { app.toastMessage = nil }
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .padding(.top, 12)
        .padding(.trailing, 16)
    }

    /// Offered only when the core is hung/unsafe: the supervisor never
    /// kills such a core automatically — the user chooses.
    @ViewBuilder
    private var forceReloadToast: some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
            Text("The core is not responding safely. Force reload it?")
                .font(.callout)
            Button("Force reload") { app.forceReloadCore() }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .accessibilityIdentifier(AccessibilityID.coreDownForceReload)
            Button("Decline") { app.declineForceReload() }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .accessibilityIdentifier(AccessibilityID.coreDownDecline)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(.bar, in: RoundedRectangle(cornerRadius: 12))
        .shadow(radius: 8, y: 2)
    }

    @ViewBuilder
    private func sheetView(_ sheet: AppSheet) -> some View {
        switch sheet {
        case .skin: WardrobeSheet()
        case .update: UpdateSheet()
        case .crashHistory: CrashHistorySheet()
        case .commandPalette: CommandPalette()
        case .progress: ProgressSheetView()
        }
    }
}
