import SwiftUI

/// The update sheet: release notes and a simulated download.
struct UpdateSheet: View {
    @Environment(AppState.self) private var app
    @Environment(\.dismiss) private var dismiss

    /// The install steps shown under the progress bar.
    private enum Stage {
        case downloading
        case verifying
        case done

        /// The localized stage title.
        var title: String {
            switch self {
            case .downloading: String(localized: "Downloading the update")
            case .verifying: String(localized: "Verifying the signature")
            case .done: String(localized: "Done")
            }
        }
    }

    @State private var isInstalling = false
    @State private var progress: Double = 0
    @State private var stage: Stage = .downloading

    var body: some View {
        SheetChrome(
            title: String(localized: "Update Available"),
            subtitle: "Stardust 0.1.0 → \(app.updateVersion)"
        ) {
            VStack(alignment: .leading, spacing: 14) {
                Text("What's New")
                    .font(.callout.weight(.semibold))

                VStack(alignment: .leading, spacing: 4) {
                    Label("A new native macOS interface", systemImage: "checkmark")
                    Label("Fixed a crash when leaving a world", systemImage: "checkmark")
                    Label("Faster build synchronization", systemImage: "checkmark")
                }
                .font(.callout)
                .foregroundStyle(.secondary)

                if isInstalling {
                    VStack(alignment: .leading, spacing: 5) {
                        HStack {
                            Text(stage.title).font(.caption)
                            Spacer()
                            Text(progress.formatted(.percent.precision(.fractionLength(0))))
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        ProgressView(value: progress)
                    }
                }
            }
            .padding(20)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        } footer: {
            Button("Later") { dismiss() }
            Button(isInstalling ? String(localized: "Updating…") : String(localized: "Update")) {
                install()
            }
            .buttonStyle(.borderedProminent)
            .disabled(isInstalling)
        }
        .frame(width: 420, height: 360)
        .interactiveDismissDisabled(isInstalling)
    }

    /// Runs the demo download; the real flow will come from the update service.
    private func install() {
        isInstalling = true
        progress = 0
        stage = .downloading

        Task {
            for step in 1...50 {
                try? await Task.sleep(for: .milliseconds(30))
                progress = Double(step) / 60
            }
            stage = .verifying
            try? await Task.sleep(for: .milliseconds(500))
            progress = 1
            stage = .done
            isInstalling = false
            dismiss()
            app.installUpdate()
        }
    }
}
