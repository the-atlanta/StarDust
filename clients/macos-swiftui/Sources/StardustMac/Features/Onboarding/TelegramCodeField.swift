import SwiftUI

/// Telegram confirmation fallback: type the code from the bot (password
/// 2FA or passwordless), or just press the allow button in Telegram
/// (the sign-in keeps waiting).
struct TelegramCodeField: View {
    @Environment(AppState.self) private var app
    @State private var code = ""
    @State private var error: String?

    var body: some View {
        VStack(spacing: 8) {
            TextField("Code from Telegram", text: $code)
                .textFieldStyle(.roundedBorder)
                .frame(width: 280)
                .accessibilityIdentifier(AccessibilityID.authCode)
                .onSubmit { submit() }
            Button("Confirm code") { submit() }
                .buttonStyle(.borderedProminent)
                .disabled(code.isEmpty)
                .accessibilityIdentifier(AccessibilityID.authCodeSubmit)
            if let error {
                Text(error).font(.caption).foregroundStyle(.red)
            }
        }
    }

    private func submit() {
        error = nil
        Task {
            do {
                try await app.backend.submitCode(code.trimmingCharacters(in: .whitespaces))
            } catch {
                self.error = AppState.humanErrorText(error)
            }
        }
    }
}
