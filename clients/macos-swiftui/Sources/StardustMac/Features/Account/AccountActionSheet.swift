import StardustClient
import SwiftUI

/// The account changes that need typed input.
enum AccountAction: String, Identifiable {
    case rename, password, unlink, delete
    var id: String { rawValue }

    var title: String {
        switch self {
        case .rename: String(localized: "Change Nickname")
        case .password: String(localized: "Change Password")
        case .unlink: String(localized: "Unlink Telegram")
        case .delete: String(localized: "Delete Account")
        }
    }
}

struct AccountActionSheet: View {
    @Environment(AppState.self) private var app
    @Environment(\.dismiss) private var dismiss
    let action: AccountAction
    let store: AccountStore

    @State private var name = ""
    @State private var password = ""
    @State private var newPassword = ""

    private var isValid: Bool {
        switch action {
        case .rename: AppState.isValidPlayerName(name) && name != app.account.username
        case .password: !password.isEmpty && newPassword.count >= 6
        case .unlink, .delete: !password.isEmpty
        }
    }

    var body: some View {
        SheetChrome(title: action.title, subtitle: app.account.username) {
            Form {
                if action == .rename {
                    TextField("New nickname", text: $name)
                        .accessibilityIdentifier(AccessibilityID.accountNameField)
                    Text("3–16 characters: letters, numbers and underscore.")
                        .font(.caption).foregroundStyle(.secondary)
                } else {
                    SecureField(action == .password ? "Current password" : "Password", text: $password)
                    if action == .password {
                        SecureField("New password", text: $newPassword)
                        Text("At least 6 characters.").font(.caption).foregroundStyle(.secondary)
                    }
                    if action == .delete {
                        Text("This cannot be undone.").foregroundStyle(.red)
                    }
                }
                if let error = store.error {
                    Text(error).font(.caption).foregroundStyle(.red)
                }
            }
            .formStyle(.grouped)
        } footer: {
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button(action.title, role: action == .delete ? .destructive : nil) { submit() }
                .disabled(!isValid || store.isBusy)
        }
        .frame(width: 420, height: 300)
        .onAppear { store.error = nil }
    }

    private func submit() {
        Task {
            let done: Bool = switch action {
            case .rename:
                await store.perform(app, success: String(localized: "Nickname changed")) {
                    try await app.backend.changeUsername(name)
                    app.account.username = name
                }
            case .password:
                await store.perform(app, success: String(localized: "Password changed")) {
                    try await app.backend.changePassword(current: password, new: newPassword)
                }
            case .unlink:
                await store.perform(app, success: String(localized: "Telegram unlinked")) {
                    try await app.backend.unlinkTelegram(password: password)
                }
            case .delete:
                await delete()
            }
            if done { dismiss() }
        }
    }

    private func delete() async -> Bool {
        do {
            try await app.backend.deleteAccount(password: password)
        } catch {
            store.error = AppState.humanErrorText(error)
            return false
        }
        await app.signOut()
        return true
    }
}
