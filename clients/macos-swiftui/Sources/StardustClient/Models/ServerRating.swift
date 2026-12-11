import Foundation

/// The server rating boards published by the site, as the core relays them.
public struct ServerRating: Sendable, Equatable {
    public struct Entry: Sendable, Equatable, Identifiable {
        public let rank: Int
        public let username: String
        public let value: UInt64
        public var id: String { username }

        public init(rank: Int, username: String, value: UInt64) {
            self.rank = rank
            self.username = username
            self.value = value
        }
    }

    public enum Board: String, Sendable, CaseIterable, Identifiable {
        case playtime, deaths, blocksMined, distance
        public var id: String { rawValue }
    }

    public var boards: [Board: [Entry]]
    /// The site did not answer and these are cached boards.
    public var stale: Bool

    public init(boards: [Board: [Entry]], stale: Bool = false) {
        self.boards = boards
        self.stale = stale
    }

    /// Playtime arrives in seconds, distance in centimetres.
    public static func format(_ value: UInt64, on board: Board) -> String {
        switch board {
        case .playtime: String(localized: "\(value / 3600) h")
        case .deaths: value.formatted()
        case .blocksMined: value.formatted()
        case .distance: String(localized: "\((value / 100_000).formatted()) km")
        }
    }
}
