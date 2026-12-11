import SwiftUI

/// The Settings scene: one toolbar tab per group of preferences.
///
/// The selected pane is remembered with `@AppStorage`, so reopening the
/// window restores the last place the user was, as macOS users expect.
struct SettingsView: View {
    @Environment(AppState.self) private var app
    @AppStorage("settings.selectedPane") private var selectedPane = SettingsPane.about.rawValue

    /// The pane selection, ignoring no-change assignments so AppKit
    /// write-backs cannot retrigger observation (see `RootView`).
    private var paneSelection: Binding<String> {
        Binding(
            get: { selectedPane },
            set: { newValue in
                if selectedPane != newValue { selectedPane = newValue }
            }
        )
    }

    var body: some View {
        TabView(selection: paneSelection) {
            SettingsGamePane()
                .tabItem { Label(SettingsPane.game.title, systemImage: SettingsPane.game.icon).accessibilityIdentifier(AccessibilityID.settingsPane(SettingsPane.game.rawValue)) }
                .tag(SettingsPane.game.rawValue)
            SettingsInterfacePane()
                .tabItem { Label(SettingsPane.interface.title, systemImage: SettingsPane.interface.icon).accessibilityIdentifier(AccessibilityID.settingsPane(SettingsPane.interface.rawValue)) }
                .tag(SettingsPane.interface.rawValue)
            SettingsAccountPane()
                .tabItem { Label(SettingsPane.account.title, systemImage: SettingsPane.account.icon).accessibilityIdentifier(AccessibilityID.settingsPane(SettingsPane.account.rawValue)) }
                .tag(SettingsPane.account.rawValue)
            SettingsLogsPane()
                .tabItem { Label(SettingsPane.logs.title, systemImage: SettingsPane.logs.icon).accessibilityIdentifier(AccessibilityID.settingsPane(SettingsPane.logs.rawValue)) }
                .tag(SettingsPane.logs.rawValue)
            SettingsAboutPane()
                .tabItem { Label(SettingsPane.about.title, systemImage: SettingsPane.about.icon).accessibilityIdentifier(AccessibilityID.settingsPane(SettingsPane.about.rawValue)) }
                .tag(SettingsPane.about.rawValue)
        }
        .frame(width: 600, height: 460)
        .task { await app.loadSettings() }
    }
}
