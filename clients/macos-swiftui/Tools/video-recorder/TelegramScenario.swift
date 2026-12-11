import AppKit

/// Register, link Telegram, sign in with a code from the bot, then with the
/// bot's allow button. `showApp`/`showBot` switch what is being filmed.
struct TelegramScenario: Sendable {
    let ui: AXDriver
    let username: String
    let password: String
    let botName: String
    let botTitle: String
    let showApp: @Sendable () throws -> Void
    let showBot: @Sendable (Telegram, String?) throws -> Void

    func run() throws {
        let bot = try Telegram(bot: botName, title: botTitle)
        try register()
        try link(bot)
        try signInWithCode(bot)
        try signInWithButton(bot)
    }

    private func register() throws {
        try ui.press("account.signOut")
        try ui.press("auth.toggleMode", child: "Create account")
        pause(1)
        try ui.type(username, into: "auth.username")
        try ui.type(password, into: "auth.password")
        pause(1)
        try ui.press("auth.submit")
        try ui.element("account.signOut", timeout: 90)
        note("registered \(username)")
        pause(2)
    }

    private func link(_ bot: Telegram) throws {
        try ui.press("account.telegramLink")
        let command = ui.text(try ui.element("account.telegramCommand"))
        guard let code = command.split(separator: " ").dropFirst().first else { throw Failure("no link code") }
        pause(3)
        try showBot(bot, String(code))
        pause(2)
        try bot.pressStart(code: String(code))
        _ = try bot.wait(forMessage: ["привязан", username])
        note("linked")
        pause(3)
        try showApp()
        try ui.element("account.telegramLinked", timeout: 30)
        pause(2.5)
    }

    private func signInWithCode(_ bot: Telegram) throws {
        try ui.press("account.signOut")
        try ui.element("auth.submit")
        try ui.press("auth.toggleMode", child: "Sign In")
        pause(1)
        try ui.type(username, into: "auth.username")
        try ui.type(password, into: "auth.password")
        try ui.press("auth.submit")
        try ui.element("auth.code")
        pause(2.5)
        try showBot(bot, nil)
        let request = try bot.wait(forMessage: ["Запрос входа", username])
        guard let range = request.range(of: #"вручную\): [0-9]{6}"#, options: .regularExpression)
        else { throw Failure("no code in the bot message") }
        pause(3.5)
        try showApp()
        try ui.type(String(request[range].suffix(6)), into: "auth.code")
        pause(1.5)
        try ui.press("auth.codeSubmit")
        try ui.element("account.signOut", timeout: 60)
        note("signed in with the code")
        pause(2.5)
    }

    private func signInWithButton(_ bot: Telegram) throws {
        let previous = bot.messages.last { $0.contains("Запрос входа") }
        try ui.press("account.signOut")
        try ui.element("auth.submit")
        pause(1)
        try ui.type(username, into: "auth.username")
        pause(1)
        try ui.press("auth.telegramSubmit")
        pause(2.5)
        try showBot(bot, nil)
        _ = try bot.wait(forMessage: ["Запрос входа", username], excluding: previous)
        pause(3)
        try bot.pressInline("Это я")
        _ = try bot.wait(forMessage: ["подтверждён", username])
        pause(2.5)
        try showApp()
        try ui.element("account.signOut", timeout: 60)
        note("signed in with the bot button")
        pause(3)
    }
}
