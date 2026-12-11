import SwiftUI

/// Log preferences: jump to the viewer and explain the missing core path.
struct SettingsLogsPane: View {
    @Environment(AppState.self) private var app
    @Environment(LauncherPreferences.self) private var preferences

    var body: some View {
        @Bindable var preferences = preferences

        return Form {
            Section {
                Toggle("Follow new lines", isOn: $preferences.followsLog)
                Button("Show in the Interface") { app.route = .logs }
                LabeledContent("Log Folder", value: String(localized: "Not reported by the core"))
            } footer: {
                Text("The core owns log files. The launcher only reads the snapshot it serves.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }
}
