import SwiftUI

/// The menu bar commands the launcher adds to the standard set.
///
/// Every toolbar and in-window action also appears here, as macOS expects.
struct StardustCommands: Commands {
    /// The app state the commands act on.
    let app: AppState
    /// Opens the Settings scene (used by the Help menu's About item).
    @Environment(\.openSettings) private var openSettings

    var body: some Commands {
        SidebarCommands()

        CommandMenu("Navigation") {
            Button("Home") { app.route = .home }
                .keyboardShortcut("1", modifiers: .command)
            Button("Build") { app.route = .build }
                .keyboardShortcut("2", modifiers: .command)
            if app.isMock {
                Button("Server") { app.route = .server }
                    .keyboardShortcut("3", modifiers: .command)
            }
            Button("News") { app.route = .news }
                .keyboardShortcut("4", modifiers: .command)
            Button("Logs") { app.route = .logs }
                .keyboardShortcut("5", modifiers: .command)
            Button("Map") { app.route = .map }
                .keyboardShortcut("6", modifiers: .command)
            Divider()
            Button("Command Palette") { app.activeSheet = .commandPalette }
                .keyboardShortcut("k", modifiers: .command)
        }

        CommandMenu("Game") {
            Button("Play") { app.play() }
                .keyboardShortcut(.return, modifiers: .command)
                .disabled(app.launchBuild?.installed != true || app.launchState.isBusy || app.launchState.isRunning || app.isBanned)
            Button("Stop") { app.stop() }
                .keyboardShortcut(".", modifiers: .command)
                .disabled(!app.launchState.isBusy && !app.launchState.isRunning)
            Button("Open Build Folder") {
                if let folder = app.launchBuild?.folder {
                    MacIntegration.reveal(folder)
                }
            }
            .disabled(app.launchBuild?.folder == nil)
            if app.isMock {
                Divider()
                Button("Check for Updates") { app.checkUpdates() }
                Button("Crash History") { app.activeSheet = .crashHistory }
            }
        }

        CommandGroup(replacing: .help) {
            Button("About Stardust") {
                UserDefaults.standard.set(SettingsPane.about.rawValue, forKey: "settings.selectedPane")
                openSettings()
            }
        }
    }
}
