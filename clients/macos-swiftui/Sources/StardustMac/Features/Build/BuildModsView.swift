import SwiftUI

/// The mod list with per-mod toggles and conflict details.
struct BuildModsView: View {
    @Environment(AppState.self) private var app
    /// The current search text; empty shows every mod.
    let search: String
    /// When true, only enabled mods are listed (Games-style filter toggle).
    var onlyEnabled: Bool = false

    private var mods: [ModItem] {
        var result = app.mods
        if onlyEnabled {
            result = result.filter(\.isEnabled)
        }
        guard !search.isEmpty else { return result }
        return result.filter {
            $0.name.localizedCaseInsensitiveContains(search)
                || $0.summary.localizedCaseInsensitiveContains(search)
        }
    }

    var body: some View {
        List(mods) { mod in
            row(for: mod)
        }
        .listStyle(.inset)
        .frame(minHeight: 280)
        .overlay {
            if mods.isEmpty {
                ContentUnavailableView(
                    "No Mods",
                    systemImage: "shippingbox",
                    description: Text("Change the search or the profile.")
                )
            }
        }
    }

    private func row(for mod: ModItem) -> some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(mod.name)
                    .font(.callout.weight(.medium))
                Text(detail(for: mod))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Spacer()

            if mod.isLocked {
                Text("other profile")
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
            } else {
                Toggle("", isOn: Binding(get: { mod.isEnabled }, set: { _ in app.toggle(modID: mod.id) }))
                    .toggleStyle(.switch)
                    .labelsHidden()
                    .controlSize(.mini)
                    .help(mod.isEnabled
                        ? String(localized: "Disable mod")
                        : String(localized: "Enable mod"))
                    .accessibilityLabel(Text(mod.name))
                    .accessibilityIdentifier(AccessibilityID.buildModToggle(mod.name))
            }
        }
        .padding(.vertical, 2)
        .contextMenu {
            Button(mod.isEnabled ? String(localized: "Disable") : String(localized: "Enable")) {
                app.toggle(modID: mod.id)
            }
            Button("Show in Finder") {
                if let folder = app.launchBuild?.folder {
                    MacIntegration.reveal(folder)
                } else {
                    app.toast(String(localized: "Build folder is not available yet"), icon: "folder")
                }
            }
        }
    }

    private func detail(for mod: ModItem) -> String {
        let size = mod.sizeMB.formatted(.number.precision(.fractionLength(1)))
        var parts = [mod.summary, String(localized: "\(size) MB")]
        if mod.isOptional { parts.append(String(localized: "optional")) }
        if let profile = mod.profile { parts.append(profile.title) }
        if !mod.conflictsWith.isEmpty {
            parts.append(String(localized: "conflicts with \(mod.conflictsWith.joined(separator: ", "))"))
        }
        return parts.joined(separator: " · ")
    }
}
