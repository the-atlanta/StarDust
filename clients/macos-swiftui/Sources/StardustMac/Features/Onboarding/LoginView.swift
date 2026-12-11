import AppKit
import SwiftUI

/// The mandatory sign-in gate before the main interface.
///
/// One form for both modes: in demo (mock backend or demo core) the
/// credentials are accepted by the demo auth service; live, they go
/// to the real core `AuthService` (register or login operation).
/// The gate always precedes the demo gate, which only applies once
/// the main UI is reached.
struct LoginView: View {
    @Environment(AppState.self) private var app
    /// Whether the mock backend is active (demo caption shown).
    let isMock: Bool
    /// Called after a successful sign-in.
    var onSignedIn: () -> Void

    private enum Mode {
        case login
        case register
    }

    @State private var mode: Mode = .login
    @State private var username = ""
    @State private var password = ""
    /// Set while a password sign-in runs: only that flow accepts a code.
    @State private var passwordFlow = false

    var body: some View {
        VStack(spacing: 16) {
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .aspectRatio(contentMode: .fit)
                .frame(width: 72, height: 72)
                .accessibilityHidden(true)
            Text("Stardust")
                .font(.title2.bold())

            Picker("Mode", selection: $mode) {
                Text("Sign In").tag(Mode.login)
                Text("Create account").tag(Mode.register)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(width: 280)
            .accessibilityIdentifier(AccessibilityID.authToggleMode)

            TextField("Username", text: $username)
                .textFieldStyle(.roundedBorder)
                .frame(width: 280)
                .accessibilityIdentifier(AccessibilityID.authUsername)
            SecureField("Password", text: $password)
                .textFieldStyle(.roundedBorder)
                .frame(width: 280)
                .accessibilityIdentifier(AccessibilityID.authPassword)

            if let error = app.authError {
                Text(error)
                    .font(.callout)
                    .foregroundStyle(.red)
                    .frame(width: 280)
                    .multilineTextAlignment(.center)
            }

            Button(mode == .register ? "Create account" : "Sign In") {
                passwordFlow = mode == .login
                Task {
                    if await app.authenticate(
                        username: username, password: password,
                        register: mode == .register) {
                        onSignedIn()
                    }
                }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .frame(width: 280)
            .disabled(username.isEmpty || password.isEmpty || app.authBusy)
            .keyboardShortcut(.defaultAction)
            .accessibilityIdentifier(AccessibilityID.authSubmit)

            if passwordFlow, app.authBusy, app.telegramStatus != nil {
                TelegramCodeField()
            }

            if app.authBusy {
                ProgressView("Working…")
                    .controlSize(.small)
            }
            if isMock {
                Text("Demo sign-in works locally only.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            telegramSection
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .contain)
    }

    /// Passwordless sign-in by the same launcher username as the
    /// password form above (nickname == Telegram identity here):
    /// the core starts the Telegram confirmation flow for the
    /// linked account. The password field is not needed for this.
    @ViewBuilder
    private var telegramSection: some View {
        VStack(spacing: 10) {
            Divider().frame(width: 280)
            Button("Sign in via Telegram") {
                passwordFlow = false
                Task {
                    if await app.signInViaTelegram(username: username) {
                        onSignedIn()
                    }
                }
            }
            .buttonStyle(.bordered)
            .frame(width: 280)
            .disabled(username.isEmpty || app.authBusy)
            .accessibilityIdentifier(AccessibilityID.authTelegramSubmit)
            if let status = app.telegramStatus {
                Text(status)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier(AccessibilityID.authTelegramStatus)
            }
        }
    }
}
