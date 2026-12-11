/// A one-time Telegram linking code: the user sends `/start <code>` to the bot.
public struct TelegramLink: Sendable, Equatable {
    public let code: String
    public let botUsername: String
    public let deepLink: String

    public init(code: String, botUsername: String, deepLink: String) {
        self.code = code
        self.botUsername = botUsername
        self.deepLink = deepLink
    }

    /// The command the bot expects.
    public var command: String { "/start \(code)" }
}
