import AppKit
import StardustClient
import SwiftUI

/// Account preferences: identity, sign-in protection and removal.
struct SettingsAccountPane: View {
    @Environment(AppState.self) private var app
    @State private var store = AccountStore()
    @State private var action: AccountAction?

    var body: some View {
        Form {
            Section("Profile") {
                LabeledContent("Name") {
                    Text(app.account.username)
                    Button("Change…") { action = .rename }
                }
                if let profile = store.profile {
                    LabeledContent("UUID") {
                        Text(profile.uuid).font(.caption.monospaced()).textSelection(.enabled)
                        Button("Copy") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(profile.uuid, forType: .string)
                        }
                    }
                    LabeledContent("Role", value: profile.isAdmin
                        ? String(localized: "administrator") : String(localized: "player"))
                } else if let error = store.error {
                    Text(error).foregroundStyle(.secondary)
                }
            }
            Section("Security") {
                if store.profile?.telegramLinked == true {
                    LabeledContent("Telegram 2FA") {
                        Text("linked")
                        Button("Unlink Telegram…") { action = .unlink }
                    }
                } else {
                    TelegramLinkSection()
                }
                LabeledContent("Password") {
                    Button("Change…") { action = .password }
                }
            }
            Section {
                Button("Sign out") { Task { await app.signOut() } }
                Button("Delete Account…", role: .destructive) { action = .delete }
            }
        }
        .formStyle(.grouped)
        .task { await store.load(app) }
        .sheet(item: $action) { AccountActionSheet(action: $0, store: store) }
    }
}
