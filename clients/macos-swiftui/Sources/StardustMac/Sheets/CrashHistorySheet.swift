import SwiftUI

/// The crash history sheet with causes and AI suggestions.
struct CrashHistorySheet: View {
    @Environment(AppState.self) private var app
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        SheetChrome(
            title: String(localized: "Crash History"),
            subtitle: String(localized: "\(app.crashes.count) entries · AI analysis")
        ) {
            List(app.crashes) { crash in
                DisclosureGroup {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(crash.cause).font(.callout)
                        LabeledContent("Severity", value: crash.severity.title)
                        if crash.aiStatus == .done {
                            Label(crash.suggestion, systemImage: "sparkles")
                                .font(.callout)
                                .foregroundStyle(.secondary)
                        } else {
                            Text("AI analysis failed.")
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
            .overlay {
                if app.crashes.isEmpty {
                    ContentUnavailableView("No Crashes", systemImage: "checkmark.seal")
                }
            }
        } footer: {
            Button("Close") { dismiss() }
        }
        .frame(width: 640, height: 480)
    }
}
