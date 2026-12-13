import AppKit
import StardustClient
import SwiftUI

/// The Stardust launcher application.
///
/// The app owns one ``AppState`` and one ``LauncherPreferences`` for the whole
/// process and injects them into every scene, so the main window, the Settings
/// window and the menu bar extra see the same data.
@main
struct StardustApp: App {
    /// The shared view state.
    @State private var app: AppState
    /// The persisted user preferences.
    @State private var preferences: LauncherPreferences
    /// Whether the menu bar extra is shown; people can turn it off in Settings.
    @AppStorage("menuBarExtra.isInserted") private var isMenuBarExtraInserted = true
    /// Whether the first-launch welcome has been completed.
    @AppStorage("onboarding.completed") private var onboardingCompleted = false
    /// Whether a sign-in already happened in an earlier run.
    @AppStorage("session.signedIn") private var signedIn = false
    /// Whether the demo gate was acknowledged this launch (never persisted).
    @State private var demoGateAcknowledged = false
    /// Token for the will-terminate observer that flushes telemetry;
    /// retained for the process lifetime.
    private static var terminateObserver: NSObjectProtocol?

    /// The startup demo gate shows in demo mode (mock backend or a core
    /// reporting demo_mode) until acknowledged for this launch.
    private var demoGateNeeded: Bool {
        (app.isMock || app.coreVersion?.demoMode == true)
            && !demoGateAcknowledged && app.flowPhase == .main
    }

    /// The menu-bar visibility binding.
    ///
    /// The setter ignores no-change assignments: the system writes the
    /// current visibility back through the binding on every scene update,
    /// and `@AppStorage` would persist and broadcast each one, driving the
    /// scene graph in an endless update loop (~100% CPU, beachball).
    private var menuBarExtraInsertedBinding: Binding<Bool> {
        Binding(
            get: { isMenuBarExtraInserted },
            set: { newValue in
                if isMenuBarExtraInserted != newValue {
                    isMenuBarExtraInserted = newValue
                }
            }
        )
    }

    /// The status dot beside the menu-bar icon: red on connection error,
    /// green while the game runs, yellow when connected and idle.
    private var statusDotColor: Color {
        if app.coreError != nil { return .red }
        if app.launchBuild?.running == true { return .green }
        return app.coreVersion != nil ? .yellow : .gray
    }

    /// Creates the app and its long-lived state.
    init() {
        // Dual-backend telemetry (HyperDX OTLP / Rustrak via Sentry) from
        // env config; without endpoint/DSN it is an honest no-op. The
        // manager is process-global and starts its background probe and
        // dispatcher tasks here; init never probes synchronously.
        let telemetryManager = TelemetryManager.start()
        // Forward every ClientLogStore entry into telemetry. The seam is
        // set AFTER start (manager must exist first) and only enqueues,
        // so appends never block or fail on telemetry.
        ClientLogStore.onRecord = { entry in
            telemetryManager.captureMessage(
                level: TelemetryManager.telemetryLevel(for: entry.level),
                target: entry.target,
                message: entry.message)
        }
        // Bounded flush on termination so queued events and in-flight
        // reporter work are not silently lost at quit.
        Self.terminateObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.willTerminateNotification,
            object: nil,
            queue: nil
        ) { _ in
            telemetryManager.flushSync(timeout: 2)
        }
        let environment = AppEnvironment.current
        let preferences = LauncherPreferences()
        _preferences = State(initialValue: preferences)
        _app = State(
            initialValue: AppState(
                backend: environment.makeBackend(),
                isMock: environment.isMock,
                homeVariant: environment.homeVariant,
                homeSheet: environment.homeSheet,
                regexVariant: environment.regexVariant,
                mockNoAdmin: environment.mockNoAdmin,
                mockServerMode: environment.mockServerMode,
                coreDownVariant: environment.coreDownVariant
            )
        )
    }

    var body: some Scene {
        WindowGroup(id: "main") {
            Group {
                if app.coreError != nil || (app.isConnecting && app.coreVersion == nil) {
                    // Core-down/connecting takes precedence over the
                    // auth gate: without a core there is nothing to
                    // authenticate against. RootView renders the
                    // splash (and full-screen logs via its button).
                    RootView()
                } else if demoGateNeeded {
                    DemoGateView { demoGateAcknowledged = true }
                } else {
                switch app.flowPhase {
                case .loading:
                    LoadingView()
                case .welcome:
                    WelcomeView {
                        onboardingCompleted = true
                        app.completeWelcome()
                    }
                case .login:
                    LoginView(
                        isMock: app.isMock,
                        onSignedIn: {
                            signedIn = true
                            app.completeLogin()
                        }
                    )
                case .main:
                    RootView()
                }
                }
            }
                .environment(app)
                .environment(preferences)
                .task { await app.connect() }
                .onAppear {
                    MacIntegration.requestNotifications()
                    app.advanceFlow(completedOnboarding: onboardingCompleted, signedIn: signedIn && (app.isMock || app.session?.authenticated != false))
                }
                .onChange(of: app.session?.authenticated) { _, authenticated in
                    // A core session (e.g. returning user, or a sign-in
                    // completed by the auth gate) opens the main UI.
                    if authenticated == true, app.flowPhase == .login {
                        signedIn = true
                        app.completeLogin()
                    }
                }
                .onChange(of: app.flowPhase) { _, phase in
                    if phase == .login { signedIn = false }
                }
                .onChange(of: app.isConnecting) { _, connecting in
                    if !connecting {
                        app.advanceFlow(completedOnboarding: onboardingCompleted, signedIn: signedIn && (app.isMock || app.session?.authenticated != false))
                    }
                }
                .onOpenURL { app.handle($0) }
                .onChange(of: app.launchState) { _, newValue in
                    guard !app.isMock, newValue == .running else { return }
                    MacIntegration.notify(
                        title: "Stardust",
                        body: String(localized: "Minecraft is running")
                    )
                }
        }
        .defaultSize(width: 1000, height: 700)
        // No `.windowResizability(.contentMinSize)`: it let the window
        // shrink below the split view's minimum column widths, and the
        // resulting resize negotiation looped forever (~100% CPU).
        .commands { StardustCommands(app: app) }

        Settings {
            SettingsView()
                .environment(app)
                .environment(preferences)
        }

        MenuBarExtra(isInserted: menuBarExtraInsertedBinding) {
            MenuBarView()
                .environment(app)
        } label: {
            HStack(spacing: 4) {
                Image(systemName: "sparkles")
                Circle()
                    .fill(statusDotColor)
                    .frame(width: 6, height: 6)
            }
            .accessibilityIdentifier(AccessibilityID.menubarExtra)
            .accessibilityLabel(Text("Stardust"))
        }
        .menuBarExtraStyle(.menu)
    }
}
