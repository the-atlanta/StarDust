import StardustClient
import SwiftUI

/// Interface preferences: core-owned animations and menu bar visibility.
struct SettingsInterfacePane: View {
    @Environment(AppState.self) private var app
    @AppStorage("menuBarExtra.isInserted") private var isMenuBarExtraInserted = true

    var body: some View {
        Form {
            Section("Behavior") {
                if let error = app.settingsError {
                    Text(error).foregroundStyle(.secondary)
                    Button("Retry") { Task { await app.loadSettings() } }
                } else if let settings = app.coreSettings {
                    Toggle("Interface animations", isOn: Binding(
                        get: { settings.animations },
                        set: { app.updateAnimations($0) }
                    ))
                } else {
                    ProgressView("Reading settings…")
                }
                Toggle("Show in the menu bar", isOn: $isMenuBarExtraInserted)
            }
            Section("Design") {
                designSwitchControls
            }
        }
        .formStyle(.grouped)
    }

    /// Core-brokered design switch: asks the core to stop this launcher
    /// safely and launch the legacy (GPUI) design detached.
    @ViewBuilder private var designSwitchControls: some View {
        Text("The core stops this launcher safely and opens the legacy design instead. The game and downloads are not touched.")
            .foregroundStyle(.secondary)
        if app.designSwitchBusy {
            ProgressView("Switching design…")
        } else if app.designSwitchNeedsForce {
            Text("Switching is not safe right now — a game or operation is running. The core refused to stop this launcher.")
                .foregroundStyle(.secondary)
            Button("Force switch to legacy design", role: .destructive) {
                app.switchToLegacyDesign(force: true)
            }
            .accessibilityIdentifier("settings.forceSwitchLegacyDesign")
            Button("Cancel") { app.designSwitchNeedsForce = false }
        } else {
            Button("Switch to legacy design") {
                app.switchToLegacyDesign()
            }
            .accessibilityIdentifier("settings.switchLegacyDesign")
        }
    }
}
