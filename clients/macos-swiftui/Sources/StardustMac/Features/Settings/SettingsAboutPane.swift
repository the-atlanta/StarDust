import AppKit
import SwiftUI

/// About preferences: versions, developer details and a settings reset.
struct SettingsAboutPane: View {
    @Environment(AppState.self) private var app
    @Environment(LauncherPreferences.self) private var preferences
    @State private var confirmsReset = false

    private var appVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.1.0"
    }

    var body: some View {
        @Bindable var preferences = preferences

        Form {
            Section("Stardust") {
                if app.isDemoMode {
                    Text("Demo mode")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier(AccessibilityID.demoSubtitle)
                }
                LabeledContent("Version", value: appVersion)
                    .accessibilityIdentifier(AccessibilityID.settingsVersion)
                LabeledContent("Core", value: app.coreVersion?.core ?? String(localized: "Not connected"))
            }
            // The launcher has no self-update yet; only the demo shows it.
            if app.isMock {
                Section("Updates") {
                    Toggle("Check automatically", isOn: $preferences.autoUpdate)
                    Toggle("Beta channel", isOn: $preferences.betaUpdates)
                    HStack {
                        Button("Check for Updates") { app.checkUpdates() }
                        Spacer()
                        Text(app.updateAvailable
                            ? String(localized: "\(app.updateVersion) available")
                            : String(localized: "Up to date"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            Section("Developer") {
                Toggle("Developer mode", isOn: $preferences.developerMode)
                    .accessibilityIdentifier(AccessibilityID.settingsDeveloperToggle)
                if preferences.developerMode {
                    developerBlock
                }
            }
            Section {
                Button("Reset All Settings…", role: .destructive) { confirmsReset = true }
            }
        }
        .formStyle(.grouped)
        .confirmationDialog("Reset all settings?", isPresented: $confirmsReset) {
            Button("Reset", role: .destructive) { preferences.reset() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Memory, Java, proxy, downloads and update preferences return to their defaults.")
        }
    }

    /// The monospaced developer dump: one selectable text block with a
    /// Copy button. Shown only while Developer mode is on.
    @ViewBuilder
    private var developerBlock: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(SettingsDeveloperInfo.text(app: app))
                .font(.system(.caption, design: .monospaced))
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 8))
                .accessibilityIdentifier(AccessibilityID.settingsDevText)
            HStack {
                Spacer()
                Button("Copy") { copyDeveloperInfo() }
                    .accessibilityIdentifier(AccessibilityID.settingsDevCopy)
            }
        }
    }

    private func copyDeveloperInfo() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(SettingsDeveloperInfo.text(app: app), forType: .string)
    }
}
