import SwiftUI

/// The menu bar extra menu: live status and quick actions from `AppState`.
///
/// Everything shown is real state: core connection/version, the primary
/// launch action, and (demo mode only) the mock server ping and online
/// count. No fabricated values in live mode.
struct MenuBarView: View {
    @Environment(AppState.self) private var app
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        statusSection

        Divider()

        primaryAction
        Button("Open Stardust") {
            openWindow(id: "main")
            NSApp.activate(ignoringOtherApps: true)
        }
        .accessibilityIdentifier(AccessibilityID.menubarOpen)
        .keyboardShortcut("o")

        Divider()

        SettingsLink {
            Text("Settings…")
        }
        .accessibilityIdentifier(AccessibilityID.menubarSettings)

        Divider()

        Button("Quit Stardust") { NSApplication.shared.terminate(nil) }
            .accessibilityIdentifier(AccessibilityID.menubarQuit)
            .keyboardShortcut("q")
    }

    /// Core connection and (demo) server status lines.
    @ViewBuilder
    private var statusSection: some View {
        if app.coreError != nil {
            Label(String(localized: "Core unavailable"), systemImage: "bolt.horizontal.circle")
        } else if let version = app.coreVersion {
            Label("Core \(version.core)", systemImage: "point.3.connected.trianglepath.dotted")
        } else {
            Label(String(localized: "Connecting…"), systemImage: "clock")
        }
        if app.isMock {
            if let message = app.serverUnavailableText {
                Label(message, systemImage: "signal.slash")
            } else if let line = app.server.summaryLine {
                Label(line, systemImage: "signal")
            }
        }
    }

    /// The primary launch action, mirroring the Home screen's button.
    @ViewBuilder
    private var primaryAction: some View {
        if app.launchState.isBusy {
            Button("Cancel", role: .cancel) { app.stop() }
                .accessibilityIdentifier(AccessibilityID.menubarCancel)
        } else if let build = app.launchBuild {
            if build.running {
                Button("Stop Game") { app.stop() }
                    .accessibilityIdentifier(AccessibilityID.menubarStop)
            } else if build.installed {
                Button("Play") {
                    if app.play() != nil { app.activeSheet = .progress; openWindow(id: "main"); NSApp.activate(ignoringOtherApps: true) }
                }
                    .accessibilityIdentifier(AccessibilityID.menubarPlay)
                    .disabled(app.isBanned)
            } else {
                Button("Install") {
                    if app.install() != nil { app.activeSheet = .progress; openWindow(id: "main"); NSApp.activate(ignoringOtherApps: true) }
                }
                .accessibilityIdentifier(AccessibilityID.menubarInstall)
            }
        }
    }
}
