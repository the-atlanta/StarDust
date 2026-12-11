/// Which Stardust server the player connects to.
///
/// The public server is what everyone sees. The test (admin) variant is
/// the draft build an administrator activates on the server side (the old
/// launcher's `is_active` build under `Role::Admin`); it is only reachable
/// for accounts with administrator access, mirroring that gate here.
enum ServerKind: String, CaseIterable, Identifiable, Sendable {
    case `public`
    case test

    var id: String { rawValue }

    /// The localized segment title.
    var title: String {
        switch self {
        case .public: String(localized: "Public Server")
        case .test: String(localized: "Test Server")
        }
    }
}

/// Availability of the server-data endpoint, as the UI must present it.
///
/// The endpoint only serves registered players and can be switched off in
/// the admin panel (then every request answers 403). A dead endpoint
/// (timeout, no network, 5xx) is a different fault from 403 and is shown
/// and recovered differently — never conflated.
enum ServerEndpointState: Equatable, Sendable {
    /// Answered 200; ``ServerStatus`` carries whichever fields were sent.
    case available
    /// Answered 403: disabled in the admin panel or no access. Honest
    /// "unavailable" state — no numbers, no fake zeros.
    case forbidden
    /// No answer at all (timeout / offline / 5xx): "no connection" with a
    /// real retry that recovers on the next successful response.
    case unreachable

    /// Maps an HTTP status code to an endpoint state.
    static func classify(httpStatusCode: Int) -> ServerEndpointState {
        switch httpStatusCode {
        case 200..<300: .available
        case 403: .forbidden
        default: .unreachable
        }
    }

    /// Any transport failure (timeout, DNS, offline) is "unreachable".
    static func classify(error: Error) -> ServerEndpointState {
        _ = error
        return .unreachable
    }

    /// The localized one-line explanation shown in place of metrics.
    var unavailableText: String? {
        switch self {
        case .available: nil
        case .forbidden: String(localized: "Server data unavailable")
        case .unreachable: String(localized: "No connection to the server")
        }
    }
}

/// Which built-in mock scenario the server endpoint plays (demo mode only).
enum MockServerMode: String, Equatable, Sendable {
    /// Full data payload.
    case available
    /// Endpoint disabled in the admin panel: 403 for everyone.
    case forbidden
    /// Endpoint silent: timeouts until a retry finally gets an answer.
    case silent
    /// 200 with only players + ping; every other metric switched off.
    case partial
}

/// The live status of the Stardust Minecraft server.
///
/// Every metric the endpoint sends is optional on the server side too:
/// MSPT, RSS, TPS, uptime, player list and ping can each be switched off
/// individually. Only fields that are present are rendered — never zeros
/// or NaN for missing ones. `host` exists in the model but is
/// intentionally never displayed in the UI.
struct ServerStatus: Equatable, Sendable {
    /// Whether the server answered the last ping.
    var isOnline: Bool = true
    /// The public address, such as `play.stardust-mc.xyz` (never shown).
    var host: String = ""
    /// Names of the players online, when the endpoint sends them.
    var players: [String]? = nil
    /// The player slot count, when sent.
    var maxPlayers: Int? = nil
    /// The round-trip time in milliseconds, when sent.
    var pingMs: Int? = nil
    /// Ticks per second, when sent.
    var tps: Double? = nil
    /// Milliseconds per tick, when sent.
    var mspt: Double? = nil
    /// Resident memory of the server process in megabytes, when sent.
    var rssMB: Double? = nil
    /// A preformatted uptime, such as `6 d 4 h`, when sent.
    var uptime: String? = nil

    /// Player names when sent, empty otherwise (for list rendering).
    var playerList: [String] { players ?? [] }

    /// Whether any metric at all was sent.
    var hasAnyMetrics: Bool {
        players != nil || maxPlayers != nil || pingMs != nil
            || tps != nil || mspt != nil || rssMB != nil || uptime != nil
    }

    /// A status with every metric switched off — header only, no numbers.
    static var empty: ServerStatus { ServerStatus(isOnline: false, host: "") }

    /// One-line summary built from present fields only, e.g.
    /// "online · 8/20 players · 42 ms"; nil when nothing was sent.
    var summaryLine: String? {
        guard hasAnyMetrics else { return nil }
        if let players, let maxPlayers, let pingMs {
            return String(localized: "online · \(players.count)/\(maxPlayers) players · \(pingMs) ms")
        }
        if let players, let pingMs {
            return String(localized: "online · \(players.count) players · \(pingMs) ms")
        }
        if let players, let maxPlayers {
            return String(localized: "online · \(players.count)/\(maxPlayers) players")
        }
        if let players {
            return String(localized: "online · \(players.count) players")
        }
        if let pingMs {
            return String(localized: "online · \(pingMs) ms")
        }
        return String(localized: "online")
    }
}

extension ServerStatus: Decodable {
    /// A player entry in either accepted shape: a bare name or an object.
    private struct PlayerEntry: Decodable {
        let name: String
    }

    /// Tolerant payload decoding: every field may be absent, and a few
    /// key spellings are accepted, so a partially switched-off endpoint
    /// payload decodes to present fields only.
    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        isOnline = try container.decodeIfPresent(Bool.self, forKey: .isOnline) ?? false
        host = try container.decodeIfPresent(String.self, forKey: .host) ?? ""
        if let names = try? container.decodeIfPresent([String].self, forKey: .players) {
            players = names
        } else if let entries = try? container.decodeIfPresent([PlayerEntry].self, forKey: .players) {
            players = entries.map(\.name)
        } else {
            players = nil
        }
        maxPlayers = try container.decodeIfPresent(Int.self, forKey: .maxPlayers)
        pingMs = try container.decodeIfPresent(Int.self, forKey: .pingMs)
            ?? container.decodeIfPresent(Int.self, forKey: .ping)
        tps = try container.decodeIfPresent(Double.self, forKey: .tps)
        mspt = try container.decodeIfPresent(Double.self, forKey: .mspt)
        rssMB = try container.decodeIfPresent(Double.self, forKey: .rssMB)
            ?? container.decodeIfPresent(Double.self, forKey: .rss)
            ?? container.decodeIfPresent(Double.self, forKey: .memoryMB)
        uptime = try container.decodeIfPresent(String.self, forKey: .uptime)
    }

    private enum CodingKeys: String, CodingKey {
        case isOnline
        case host
        case players
        case maxPlayers
        case pingMs
        case ping
        case tps
        case mspt
        case rssMB
        case rss
        case memoryMB
        case uptime
    }
}
