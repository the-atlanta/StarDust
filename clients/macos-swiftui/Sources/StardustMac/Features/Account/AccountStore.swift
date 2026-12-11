import Observation
import StardustClient
import SwiftUI

/// The account page's data, read through the core, and its changes.
@Observable @MainActor
final class AccountStore {
    var profile: AccountProfile?
    var ranks: [ServerRating.Board: ServerRating.Entry] = [:]
    var error: String?
    var isBusy = false

    func load(_ app: AppState) async {
        do {
            let profile = try await app.backend.accountProfile()
            self.profile = profile
            error = nil
            app.account.username = profile.username
            app.account.uuid = profile.uuid
            app.account.isAdmin = profile.isAdmin
            app.account.telegramLinked = profile.telegramLinked
            app.account.banReason = profile.banReason
        } catch {
            self.error = AppState.humanErrorText(error)
        }
        guard let name = profile?.username, let rating = try? await app.backend.serverRating() else { return }
        ranks = rating.boards.compactMapValues { entries in
            entries.first { $0.username.caseInsensitiveCompare(name) == .orderedSame }
        }
    }

    /// Runs one change and reloads. Returns whether it succeeded.
    @discardableResult
    func perform(_ app: AppState, success: String, _ change: () async throws -> Void) async -> Bool {
        isBusy = true
        defer { isBusy = false }
        do {
            try await change()
        } catch {
            self.error = AppState.humanErrorText(error)
            app.toast(self.error ?? "", icon: "exclamationmark.circle")
            return false
        }
        app.toast(success, icon: "checkmark.circle.fill")
        await load(app)
        return true
    }
}
