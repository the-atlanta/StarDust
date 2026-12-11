import SwiftUI

/// The build screen: profile selection, conflicts and per-category lists.
struct BuildView: View {
    @Environment(AppState.self) private var app
    @Environment(LauncherPreferences.self) private var preferences
    @Environment(\.openSettings) private var openSettings
    @State private var tab: Tab = .mods
    @State private var search = ""
    @State private var onlyEnabledMods = false

    /// The lists of the build screen.
    enum Tab: String, CaseIterable, Identifiable {
        case mods
        case shaders
        case packs
        case crashes

        var id: String { rawValue }

        /// The localized segment title.
        var title: String {
            switch self {
            case .mods: String(localized: "Mods")
            case .shaders: String(localized: "Shaders")
            case .packs: String(localized: "Resource Packs")
            case .crashes: String(localized: "Crashes")
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            header
            profileBar
            if app.selectedProfile == .custom {
                customSummaryRow
            }
            warningBanner
            Picker("Section", selection: $tab) {
                ForEach(Tab.allCases) { item in
                    Text(item.title)
                        .tag(item)
                        .accessibilityIdentifier(AccessibilityID.buildTab(item.rawValue))
                }
            }
            .accessibilityIdentifier(AccessibilityID.buildSectionPicker)
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(maxWidth: 400)

            switch tab {
            case .mods: BuildModsView(search: search, onlyEnabled: onlyEnabledMods)
            case .shaders: BuildShadersView(search: search)
            case .packs: BuildPacksView(search: search)
            case .crashes: BuildCrashesView(search: search)
            }
        }
        .padding()
        .searchable(text: $search, placement: .toolbar, prompt: Text("Search"))
        .toolbar {
            ToolbarItem {
                Menu {
                    Toggle("Enabled only", isOn: $onlyEnabledMods)
                } label: {
                    Image(systemName: "line.3.horizontal")
                }
                .menuIndicator(.hidden)
                .accessibilityIdentifier(AccessibilityID.buildFilter)
                .help("Filter")
                .accessibilityLabel(Text("Filter"))
            }
            ToolbarItem {
                Button {
                    // Real re-check: refetch the build snapshot from the
                    // backend and report the outcome (no fake "started").
                    Task {
                        do {
                            app.launchBuild = try await app.backend.build()
                            app.toast(String(localized: "Build is up to date"), icon: "checkmark.circle.fill")
                        } catch {
                            app.toast(AppState.humanErrorText(error), icon: "exclamationmark.circle")
                        }
                    }
                } label: {
                    Label("Sync", systemImage: "arrow.triangle.2.circlepath")
                }
                .accessibilityIdentifier(AccessibilityID.buildSync)
                .help("Check and download changed build files")
            }
        }
    }

    private var header: some View {
        HStack(alignment: .center, spacing: 12) {
            Image(systemName: "shippingbox.fill")
                .font(.system(size: 40))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    Text("Stardust \(app.build.version)")
                        .font(.title2)
                        .bold()
                    if app.hasTestServerAccess, app.selectedServerKind == .test {
                        Text(String(localized: "Test Build"))
                            .font(.caption.weight(.semibold))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(.quaternary, in: Capsule())
                    }
                }
                Text("Minecraft \(app.build.minecraft) · NeoForge · \(app.build.modCount) mods · \(app.build.size)")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }

            Spacer()

            if let folder = app.launchBuild?.folder {
                Button("Open Folder", systemImage: "folder") {
                    MacIntegration.reveal(folder)
                }
                .accessibilityIdentifier(AccessibilityID.buildOpenFolder)
                .buttonStyle(.bordered)
                .controlSize(.small)
                .help("Show the build folder in Finder")
            }
        }
    }

    private var profileBar: some View {
        HStack {
            Picker("Profile", selection: Binding(
                get: { app.selectedProfile },
                set: { app.select(profile: $0) }
            )) {
                ForEach(ModProfile.allCases) { profile in
                    Text(profile.title)
                        .tag(profile)
                        .accessibilityIdentifier(AccessibilityID.buildProfile(profile.rawValue))
                }
            }
            .accessibilityIdentifier(AccessibilityID.buildProfilePicker)
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(maxWidth: 380)

            Spacer()

            Text("Enabled \(app.enabledModCount) of \(app.mods.count)")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    /// Compact Custom summary: the editable fields (memory, Java, JVM
    /// arguments) live in Settings ▸ Game, not inline on this screen.
    private var customSummaryRow: some View {
        HStack(spacing: 8) {
            Text(customSummary)
                .font(.caption)
                .foregroundStyle(.secondary)
            Button("Game Settings…") {
                UserDefaults.standard.set(SettingsPane.game.rawValue, forKey: "settings.selectedPane")
                openSettings()
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier(AccessibilityID.buildGameSettings)
            .foregroundStyle(.tint)
            .font(.caption)
            Spacer()
        }
    }

    /// One-line summary of the Custom preferences, e.g. "Custom · 6 GB · Zulu".
    private var customSummary: String {
        let provider = preferences.javaProvider == .custom
            ? String(localized: "Custom Path…")
            : preferences.javaProvider.title
        return String(localized: "Custom · \(Int(preferences.memoryGB)) GB · \(provider)")
    }

    /// Non-fatal warning banner: incompatible mods may make the launch
    /// unstable, but Play is never blocked. Live warnings come from the
    /// core snapshot verbatim; mock warnings derive from enabled pairs.
    @ViewBuilder
    private var warningBanner: some View {
        if !app.launchWarnings.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(Array(app.launchWarnings.enumerated()), id: \.offset) { _, warning in
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                            .accessibilityHidden(true)
                        Text(warning)
                            .font(.callout)
                        Spacer(minLength: 0)
                    }
                }
                if app.isMock, !app.activeConflicts.isEmpty {
                    HStack(spacing: 8) {
                        // Key by the disabled mod's identity, never by
                        // index: disabling shrinks the array mid-update
                        // and an index-keyed row can subscript past the
                        // end (crash in this closure, 2026-12-11).
                        ForEach(app.activeConflicts, id: \.1.id) { pair in
                            Button("Disable \(pair.1.name)") { app.toggle(modID: pair.1.id) }
                                .accessibilityIdentifier(AccessibilityID.buildDisableConflict(pair.1.name))
                                .controlSize(.small)
                        }
                        Spacer()
                    }
                }
            }
            .padding(12)
            .background(Color.orange.opacity(0.15), in: RoundedRectangle(cornerRadius: 12))
            .accessibilityIdentifier(AccessibilityID.buildWarningBanner)
            .accessibilityElement(children: .contain)
        }
    }
}
