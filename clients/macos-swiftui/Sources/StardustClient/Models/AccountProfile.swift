import Foundation

/// The signed-in account as the backend describes it. Parts the backend does
/// not give (coins, playtime, badges) are absent, never invented.
public struct AccountProfile: Equatable, Sendable {
    public struct Badge: Equatable, Sendable, Identifiable {
        public let id: Int
        public let emoji: String
        public let label: String
        public let color: String
        public init(id: Int, emoji: String, label: String, color: String) {
            self.id = id; self.emoji = emoji; self.label = label; self.color = color
        }
    }

    public struct Gradient: Equatable, Sendable, Identifiable {
        public let id: Int
        public let label: String
        public let start: String
        public let end: String
        public init(id: Int, label: String, start: String, end: String) {
            self.id = id; self.label = label; self.start = start; self.end = end
        }
    }

    public var username: String
    public var uuid: String
    public var isAdmin: Bool
    public var telegramLinked: Bool
    public var banReason: String?
    public var badges: [Badge]
    public var gradients: [Gradient]
    public var activeBadgeID: Int?
    public var activeGradientID: Int?
    public var coins: Int?
    public var playtimeSeconds: Int?

    public init(
        username: String, uuid: String, isAdmin: Bool = false, telegramLinked: Bool = false,
        banReason: String? = nil, badges: [Badge] = [], gradients: [Gradient] = [],
        activeBadgeID: Int? = nil, activeGradientID: Int? = nil, coins: Int? = nil,
        playtimeSeconds: Int? = nil
    ) {
        self.username = username; self.uuid = uuid; self.isAdmin = isAdmin
        self.telegramLinked = telegramLinked; self.banReason = banReason
        self.badges = badges; self.gradients = gradients
        self.activeBadgeID = activeBadgeID; self.activeGradientID = activeGradientID
        self.coins = coins; self.playtimeSeconds = playtimeSeconds
    }
}

/// What the core should draw. Without `skin` it uses the account's own skin.
public struct PlayerRenderRequest: Hashable, Sendable {
    public var yaw: Double
    public var pose: String
    public var hideCape: Bool
    public var skin: Data?
    public var slim: Bool?
    public var width: Int
    public var height: Int

    public init(
        yaw: Double = 0, pose: String = "stand", hideCape: Bool = false, skin: Data? = nil,
        slim: Bool? = nil, width: Int = 480, height: Int = 640
    ) {
        self.yaw = yaw; self.pose = pose; self.hideCape = hideCape
        self.skin = skin; self.slim = slim; self.width = width; self.height = height
    }
}

/// A piece of text in the game's font; `end` makes it a gradient.
public struct GameTextRun: Hashable, Sendable {
    public var text: String
    public var color: String
    public var end: String
    public init(_ text: String, color: String = "#ffffff", end: String = "") {
        self.text = text; self.color = color; self.end = end
    }
}

/// One baked view: yaw is `index * 360 / frameCount`.
public struct TurntableFrame: Equatable, Sendable {
    public let index: Int
    public let png: Data
    public let hasCape: Bool
    public init(index: Int, png: Data, hasCape: Bool) {
        self.index = index; self.png = png; self.hasCape = hasCape
    }
}
