/// The signed-in Stardust account.
struct Account: Equatable, Sendable {
    /// The in-game name.
    var username: String
    /// The account UUID, without dashes.
    var uuid: String
    /// A short badge glyph shown next to the name.
    var badge: String?
    /// Whether the account has administrator rights.
    var isAdmin: Bool
    /// Whether a Telegram chat is linked for two-factor confirmation.
    var telegramLinked: Bool
    /// The reason for a server ban, when the account is banned.
    var banReason: String?

    /// Whether the account is banned from the server.
    var isBanned: Bool { banReason != nil }
}
