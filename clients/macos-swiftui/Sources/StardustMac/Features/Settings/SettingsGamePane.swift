import StardustClient
import SwiftUI

/// Game preferences: memory, Java runtime, proxy and download concurrency.
struct SettingsGamePane: View {
    @Environment(AppState.self) private var app
    @Environment(LauncherPreferences.self) private var preferences
    @AppStorage("tips.settingsGame.seen") private var tipSeen = false

    var body: some View {
        @Bindable var preferences = preferences

        Form {
            if !tipSeen {
                Section {
                    TipCardView(
                        title: String(localized: "Memory tip"),
                        text: String(localized: "Above 8 GB rarely helps most modpacks. Leave headroom for the system."),
                        onDismiss: { tipSeen = true }
                    )
                    .listRowBackground(Color.clear)
                }
            }
            Section("Minecraft Memory") {
                LabeledContent("Allocated Memory") {
                    HStack(spacing: 8) {
                        Slider(value: $preferences.memoryGB, in: 4...16, step: 1)
                            .accessibilityIdentifier("settings.game.memory")
                        Text("\(Int(preferences.memoryGB)) GB")
                            .monospacedDigit()
                            .frame(width: 52, alignment: .trailing)
                    }
                }
            }
            Section {
                Picker("Java", selection: $preferences.javaProvider) {
                    ForEach(LauncherPreferences.JavaProvider.allCases) { provider in
                        Text(provider.title).tag(provider)
                    }
                }
                .accessibilityIdentifier("settings.game.java")
                if preferences.javaProvider == .custom {
                    TextField("Java Path", text: $preferences.customJavaPath, prompt: Text("/usr/local/opt/openjdk/bin/java"))
                        .textFieldStyle(.roundedBorder)
                        .accessibilityIdentifier("settings.game.javaPath")
                }
                TextField("JVM Arguments", text: $preferences.jvmArguments, prompt: Text("-Xmx6G -XX:+UseG1GC"))
                    .textFieldStyle(.roundedBorder)
                    .accessibilityIdentifier("settings.game.jvmArguments")
                Picker("Proxy", selection: $preferences.proxyMode) {
                    ForEach(LauncherPreferences.ProxyMode.allCases) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .accessibilityIdentifier("settings.game.proxy")
                Stepper("Parallel downloads: \(preferences.downloadConcurrency)",
                        value: $preferences.downloadConcurrency, in: 1...16)
                    .accessibilityIdentifier("settings.game.concurrency")
            } header: {
                Text("Java and Network")
            } footer: {
                // Memory, Java and proxy have no core settings fields
                // yet: they persist locally only. Parallel downloads is
                // sent to the core on change (see onChange below).
                Text("Memory, Java and proxy are saved on this Mac for now; the core does not accept them yet. Parallel downloads are sent to the core.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .onChange(of: preferences.downloadConcurrency) { _, newValue in
            Task {
                do {
                    app.coreSettings = try await app.backend.updateSettings(
                        .init(downloadConcurrency: UInt32(newValue)))
                } catch {
                    app.toast(AppState.humanErrorText(error), icon: "exclamationmark.circle")
                }
            }
        }
    }
}
