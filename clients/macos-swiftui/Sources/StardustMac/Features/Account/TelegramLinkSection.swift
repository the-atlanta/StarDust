import AppKit
import StardustClient
import SwiftUI

/// Links the signed-in account to Telegram: shows the `/start` command for
/// the bot and waits until the server reports the account as linked.
struct TelegramLinkSection: View {
    @Environment(AppState.self) private var app
    @State private var linked: Bool?
    @State private var link: TelegramLink?
    @State private var error: String?

    var body: some View {
        VStack(spacing: 8) {
            if linked == true {
                Label("Telegram linked", systemImage: "checkmark.seal.fill")
                    .foregroundStyle(.green)
                    .accessibilityIdentifier(AccessibilityID.accountTelegramLinked)
            } else if let link {
                Text("Send this command to the bot:")
                    .font(.callout)
                Text(link.command)
                    .font(.system(.title3, design: .monospaced))
                    .textSelection(.enabled)
                    .accessibilityIdentifier(AccessibilityID.accountTelegramCommand)
                if let url = URL(string: link.deepLink), !link.deepLink.isEmpty {
                    Button("Open @\(link.botUsername)", systemImage: "paperplane") {
                        NSWorkspace.shared.open(url)
                    }
                }
                ProgressView("Waiting for Telegram…").controlSize(.small)
            } else {
                // `linked == nil` (first poll pending, or a backend
                // without linking) must not render an empty section:
                // offer the link action, the poll updates the state.
                Button("Link Telegram", systemImage: "paperplane") { start() }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier(AccessibilityID.accountTelegramLink)
            }
            if let error {
                Text(error).font(.caption).foregroundStyle(.red)
            }
        }
        .task(id: link) { await poll() }
    }

    private func start() {
        error = nil
        Task {
            do {
                link = try await app.backend.startTelegramLink()
            } catch {
                self.error = AppState.humanErrorText(error)
            }
        }
    }

    /// One check on appear; then, while a code is shown, until linked.
    private func poll() async {
        while !Task.isCancelled {
            // Backends without linking leave the section empty.
            if let state = try? await app.backend.telegramLinked() { linked = state }
            if linked == true || link == nil { return }
            try? await Task.sleep(for: .seconds(2))
        }
    }
}
