import SwiftUI

/// Startup gate shown before the main UI whenever demo data is active
/// (mock backend or a core reporting `demo_mode`): centered logo,
/// title, a short explanation and Continue / Quit actions, in the
/// style of Apple's welcome sheets. Shown on every demo launch; there
/// is deliberately no persistent Demo badge anywhere else in the UI.
struct DemoGateView: View {
    /// Called when the user chooses to continue into the demo.
    var onContinue: () -> Void

    var body: some View {
        VStack(spacing: 20) {
            Image("ServerLogo")
                .resizable()
                .scaledToFit()
                .frame(width: 96, height: 96)
                .accessibilityHidden(true)

            Text("You're in demo mode")
                .font(.title2.bold())
                .accessibilityIdentifier(AccessibilityID.demoGateTitle)

            Text("Stardust is running on demo data. Your real account and game data are not used.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 340)
                .accessibilityIdentifier(AccessibilityID.demoGateBody)

            Button("Continue") { onContinue() }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .frame(width: 220)
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier(AccessibilityID.demoGateContinue)

            Button("Quit") { NSApplication.shared.terminate(nil) }
                .buttonStyle(.bordered)
                .controlSize(.large)
                .frame(width: 220)
                .accessibilityIdentifier(AccessibilityID.demoGateQuit)
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        // NOTE: no identifier on this container — a container-level id
        // cascades onto (and overwrites) the child controls' own ids.
    }
}
