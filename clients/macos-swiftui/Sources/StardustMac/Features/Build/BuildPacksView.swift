import SwiftUI

/// The resource pack list with install and remove actions.
struct BuildPacksView: View {
    @Environment(AppState.self) private var app
    /// The current search text; empty shows every pack.
    let search: String

    private var packs: [ResourcePack] {
        guard !search.isEmpty else { return app.resourcePacks }
        return app.resourcePacks.filter {
            $0.name.localizedCaseInsensitiveContains(search)
                || $0.author.localizedCaseInsensitiveContains(search)
        }
    }

    var body: some View {
        List(packs) { pack in
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(pack.name).font(.callout.weight(.medium))
                    Text("\(pack.author) · \(pack.size)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button(pack.isInstalled ? String(localized: "Remove") : String(localized: "Download")) {
                    app.toggleResourcePack(pack.id)
                }
                .accessibilityIdentifier(AccessibilityID.buildPackAction(pack.name))
                .accessibilityLabel(Text("\(pack.name): \(pack.isInstalled ? String(localized: "Remove") : String(localized: "Download"))"))
                .controlSize(.small)
            }
            .padding(.vertical, 2)
        }
        .listStyle(.inset)
        .frame(minHeight: 280)
        .overlay {
            if packs.isEmpty {
                ContentUnavailableView("No Resource Packs", systemImage: "paintpalette")
            }
        }
    }
}
