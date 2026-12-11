import AppKit
import SwiftUI

/// The first-launch welcome screen, shown once before sign-in.
struct WelcomeView: View {
    /// Called when the user continues past the welcome.
    var onContinue: () -> Void

    var body: some View {
        VStack(spacing: 18) {
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .aspectRatio(contentMode: .fit)
                .frame(width: 96, height: 96)
                .accessibilityHidden(true)
            Text("Welcome to Stardust")
                .font(.largeTitle.bold())
                .multilineTextAlignment(.center)
            Text("A native launcher for the Stardust core.")
                .font(.title3)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            Button("Continue", action: onContinue)
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .frame(width: 240)
                .padding(.top, 8)
                .keyboardShortcut(.defaultAction)
            Text("By continuing you agree to play fair on the Stardust server.")
                .font(.caption)
                .foregroundStyle(.tertiary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 420)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(32)
    }
}
