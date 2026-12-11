import SwiftUI

/// The shader pack list with install and remove actions.
struct BuildShadersView: View {
    @Environment(AppState.self) private var app
    /// The current search text; empty shows every shader.
    let search: String

    private var shaders: [ShaderPack] {
        guard !search.isEmpty else { return app.shaders }
        return app.shaders.filter {
            $0.name.localizedCaseInsensitiveContains(search)
                || $0.author.localizedCaseInsensitiveContains(search)
        }
    }

    var body: some View {
        List(shaders) { shader in
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(shader.name).font(.callout.weight(.medium))
                    Text("\(shader.author) · \(shader.downloads) downloads")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Text(shader.isInstalled ? String(localized: "installed") : String(localized: "not installed"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Button(shader.isInstalled ? String(localized: "Remove") : String(localized: "Download")) {
                    app.toggleShader(shader.id)
                }
                .accessibilityIdentifier(AccessibilityID.buildShaderAction(shader.name))
                .accessibilityLabel(Text("\(shader.name): \(shader.isInstalled ? String(localized: "Remove") : String(localized: "Download"))"))
                .controlSize(.small)
            }
            .padding(.vertical, 2)
        }
        .listStyle(.inset)
        .frame(minHeight: 280)
        .overlay {
            if shaders.isEmpty {
                ContentUnavailableView("No Shaders", systemImage: "sparkles")
            }
        }
    }
}
