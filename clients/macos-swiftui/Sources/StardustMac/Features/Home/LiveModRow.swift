import StardustClient
import SwiftUI

/// An optional mod of the live build; clicking turns it on or off.
struct LiveModRow: View {
    @Environment(AppState.self) private var app
    let mod: ModChoice

    var body: some View {
        Button { Task { await app.toggleLiveMod(mod) } } label: {
            HStack(spacing: 8) {
                Image(systemName: mod.enabled ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(mod.enabled ? Color.accentColor : .secondary)
                    .accessibilityHidden(true)
                Text(mod.name).lineLimit(1)
                Spacer(minLength: 0)
                Text(mod.version).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(AccessibilityID.homeModRow(mod.id))
        .accessibilityValue(mod.enabled ? String(localized: "Enabled") : String(localized: "Disabled"))
    }
}
