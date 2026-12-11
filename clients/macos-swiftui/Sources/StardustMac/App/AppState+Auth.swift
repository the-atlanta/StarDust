import StardustClient

extension AppState {

    /// Registers (register=true) or signs in via the core auth
    /// service. On success the account name follows the session
    /// profile (falling back to the typed username). Failures surface
    /// as human text in ``authError`` — never raw RPC errors.
    /// - Returns: whether a session is now authenticated.
    @discardableResult
    func authenticate(username: String, password: String, register: Bool) async -> Bool {
        let name = username.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, !password.isEmpty else {
            authError = String(localized: "Enter a username and password.")
            return false
        }
        authBusy = true
        authError = nil
        defer {
            authBusy = false
            telegramStatus = nil
        }
        do {
            if register {
                try await backend.register(username: name, password: password)
            } else {
                // With Telegram linked the sign-in waits for a code or the
                // bot button; the status text drives the code field.
                try await backend.login(username: name, password: password) { [weak self] progress in
                    guard progress.phase == "auth.awaiting_telegram" else { return }
                    let text = progress.hint ?? Self.telegramStatusText(phase: progress.phase)
                    Task { @MainActor in self?.telegramStatus = text }
                }
            }
        } catch {
            authError = Self.humanErrorText(error)
            ClientLogStore.shared.append(
                source: .launcher, level: .warn, target: "app",
                message: "auth \(register ? "register" : "login") failed: \(Self.humanErrorText(error))")
            return false
        }
        return await pollSession(username: name)
    }

    /// After a successful auth operation, polls the session briefly
    /// (the core may publish it a beat after the operation ends).
    private func pollSession(username name: String) async -> Bool {
        for _ in 0..<10 {
            if let current = try? await backend.session(), current.authenticated {
                session = current
                account.username = current.username ?? name
                ClientLogStore.shared.append(
                    source: .launcher, level: .info, target: "app",
                    message: "signed in as \(account.username)")
                return true
            }
            try? await Task.sleep(for: .milliseconds(300))
        }
        authError = String(localized: "Sign-in did not complete. Please try again.")
        return false
    }

    /// Passwordless sign-in by launcher username via Telegram:
    /// the core starts the confirmation flow; status text follows
    /// the operation phases until the session exists.
    @discardableResult
    func signInViaTelegram(username: String) async -> Bool {
        let name = username.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else {
            authError = String(localized: "Enter a username and password.")
            return false
        }
        authBusy = true
        authError = nil
        telegramStatus = String(localized: "Contacting Telegram…")
        defer {
            authBusy = false
            telegramStatus = nil
        }
        do {
            try await backend.signInViaTelegram(username: name) { [weak self] progress in
                guard let self else { return }
                // Backend hint wins verbatim when provided.
                let text = progress.hint ?? Self.telegramStatusText(phase: progress.phase)
                Task { @MainActor in self.telegramStatus = text }
            }
        } catch {
            authError = Self.humanErrorText(error)
            ClientLogStore.shared.append(
                source: .launcher, level: .warn, target: "app",
                message: "telegram sign-in failed: \(Self.humanErrorText(error))")
            return false
        }
        return await pollSession(username: name)
    }

    /// Human status for a Telegram-flow operation phase.
    nonisolated static func telegramStatusText(phase: String) -> String {
        switch phase {
        case "auth.awaiting_telegram":
            String(localized: "Confirm in Telegram — waiting for the bot to approve…")
        case "auth.authenticated":
            String(localized: "Done")
        default:
            String(localized: "Contacting Telegram…")
        }
    }

    /// Signs out through the core and returns to the login gate.
    /// The main store's game instance is untouched — only the
    /// session ends.
    func signOut() async {
        do {
            try await backend.logout()
        } catch {
            ClientLogStore.shared.append(
                source: .protocol, level: .warn, target: "core",
                message: "logout failed: \(Self.humanErrorText(error))")
        }
        session = .anonymous
        account.username = SampleData.account.username
        flowPhase = .login
        ClientLogStore.shared.append(
            source: .launcher, level: .info, target: "app",
            message: "signed out")
    }
}
