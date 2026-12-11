import SwiftUI

/// The crash list with expandable causes and AI suggestions.
struct BuildCrashesView: View {
    @Environment(AppState.self) private var app
    /// The current search text; empty shows every crash.
    let search: String

    private var crashes: [CrashEntry] {
        guard !search.isEmpty else { return app.crashes }
        return app.crashes.filter {
            $0.summary.localizedCaseInsensitiveContains(search)
                || $0.cause.localizedCaseInsensitiveContains(search)
        }
    }

    var body: some View {
        List(crashes) { crash in
            DisclosureGroup {
                VStack(alignment: .leading, spacing: 6) {
                    Text(crash.cause).font(.callout)
                    if crash.aiStatus == .done {
                        Label(crash.suggestion, systemImage: "sparkles")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    } else {
                        Text("AI analysis is unavailable.")
                            .font(.callout)
                            .foregroundStyle(.tertiary)
                    }
                }
                .padding(.vertical, 4)
            } label: {
                HStack(spacing: 8) {
                    Text(crash.summary).font(.callout.weight(.medium))
                    Spacer()
                    Text(crash.date).font(.caption).foregroundStyle(.tertiary)
                }
            }
        }
        .listStyle(.inset)
        .frame(minHeight: 280)
        .overlay {
            if crashes.isEmpty {
                ContentUnavailableView("No Crashes", systemImage: "checkmark.seal")
            }
        }
    }
}
