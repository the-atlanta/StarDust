import StardustClient
import SwiftUI

/// Operation progress as a sheet of the main window: stage, one bar,
/// size and time left. **Cancel** aborts; **Hide** (or Esc) only closes the
/// sheet and Home's thin progress line reopens it. It closes itself on
/// success and stays with the error and **Retry** on failure.
struct ProgressSheetView: View {
    @Environment(AppState.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var estimate = ProgressEstimate()

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(buildName)
                .font(.title3.bold())
                .lineLimit(1)
                .accessibilityIdentifier(AccessibilityID.progressTitle)
            stageSection
            buttons
        }
        .padding(20)
        .frame(width: 420)
        .onChange(of: app.launchProgress?.etaSecs) { _, eta in estimate.add(etaSecs: eta) }
        .onChange(of: app.launchState, initial: true) { _, new in
            if new == .running || new == .idle { app.activeSheet = nil }
        }
    }

    /// Build display name (placeholder builds carry an empty name).
    private var buildName: String {
        if let name = app.launchBuild?.name, !name.isEmpty { return name }
        return "Stardust"
    }

    /// Stage line, determinate bar and failure text by operation state.
    @ViewBuilder
    private var stageSection: some View {
        VStack(spacing: 12) {
            if case .failed(let reason) = app.launchState {
                Text(reason)
                    .font(.callout)
                    .foregroundStyle(.orange)
                    .multilineTextAlignment(.center)
                    .textSelection(.enabled)
                    .accessibilityIdentifier(AccessibilityID.progressStage)
            } else if app.launchState.isBusy {
                Text(stageText)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .accessibilityIdentifier(AccessibilityID.progressStage)
                thickBar
                if let progress = app.launchProgress, progress.fraction > 0 {
                    Text(percentText(progress))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            } else {
                Text(stageText)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier(AccessibilityID.progressStage)
            }
        }
        .frame(minHeight: 76)
    }

    /// Thick determinate progress bar (core fraction, clamped).
    private var thickBar: some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(Color.secondary.opacity(0.25))
                Capsule().fill(Color.accentColor)
                    .frame(width: geo.size.width * clampedFraction)
            }
        }
        .frame(height: 14)
        .accessibilityIdentifier(AccessibilityID.progressBar)
        .accessibilityValue(Text("\(Int(clampedFraction * 100))%"))
    }

    private var clampedFraction: Double {
        guard let fraction = app.launchProgress?.fraction else { return 0 }
        return min(max(fraction, 0), 1)
    }

    /// Percent plus downloaded/total MB and the settled time left.
    private func percentText(_ progress: OperationProgress) -> String {
        var text = "\(Int(progress.fraction * 100))%"
        if let downloaded = progress.downloadedBytes {
            let doneMB = downloaded / 1_048_576
            if let total = progress.totalBytes, total > 0 {
                text += " · \(doneMB) / \(total / 1_048_576) MB"
            } else {
                text += " · \(doneMB) MB"
            }
        }
        if let left = estimate.seconds() {
            text += " · " + (left < 60
                ? String(localized: "\(left)s left") : String(localized: "\(left / 60) min left"))
        }
        return text
    }

    /// Current stage text: core phase mapped to a label, falling back
    /// to the launch-state label before the first snapshot arrives.
    private var stageText: String {
        if let progress = app.launchProgress {
            return HomeView.phaseLabel(progress.phase)
        }
        switch app.launchState {
        case .downloading: return String(localized: "Installing the build…")
        case .launching: return String(localized: "Launching the game…")
        case .preparing: return String(localized: "Stopping the game…")
        default: return ""
        }
    }

    /// Cancel (abort) / Retry (failed) / Close (hide only) actions:
    /// standard buttons, trailing, like a system progress sheet. Esc
    /// closes the window and never aborts the operation.
    @ViewBuilder
    private var buttons: some View {
        HStack(spacing: 8) {
            Spacer()
            if app.launchState.isBusy {
                Button("Cancel") { app.stop() }
                    .accessibilityIdentifier(AccessibilityID.progressCancel)
            }
            Button("Hide") { dismiss() }
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier(AccessibilityID.progressClose)
            if case .failed = app.launchState {
                Button("Retry") { retry() }
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier(AccessibilityID.progressRetry)
            }
        }
        .controlSize(.large)
    }

    /// Re-runs the failed operation (install when missing, else launch).
    private func retry() {
        if app.launchBuild?.installed == true {
            _ = app.play()
        } else {
            _ = app.install()
        }
    }
}


