import SwiftUI

/// The top-level areas of the launcher.
enum Route: String, CaseIterable, Identifiable, Hashable {
    /// The landing screen with the primary launch action.
    case home
    /// Mods, shaders, resource packs and crash reports.
    case build
    /// Server status and the online player list.
    case server
    /// Posts published by the team.
    case news
    /// Game and launcher logs with search and filtering.
    case logs
    /// The public server map, loaded through the core's local proxy.
    case map
    /// The games-library style list of builds (Games app patterns).
    case library
    /// The account page (skin preview + rename), opened from the sidebar
    /// account row — an embedded page like Map, never a separate window.
    case account
    /// Achievements (Games-app style). In the sidebar only while demo
    /// data or server data exists; hidden entirely otherwise.
    case achievements
    /// The server rating published by the site.
    case rating

    /// The routes shown directly in the sidebar.
    /// (`library` stays routable in code but is intentionally not linked
    /// from the UI: the Games integration is the App Store listing, not
    /// an in-app screen.)
    static let sidebar: [Self] = [.home, .build, .news, .logs, .map, .rating]

    var id: String { rawValue }

    /// The localized name of the area.
    var title: String {
        switch self {
        case .home: String(localized: "Home")
        case .build: String(localized: "Build")
        case .server: String(localized: "Server")
        case .news: String(localized: "News")
        case .logs: String(localized: "Logs")
        case .map: String(localized: "Map")
        case .library: String(localized: "Games")
        case .account: String(localized: "Account")
        case .achievements: String(localized: "Achievements")
        case .rating: String(localized: "Rating")
        }
    }

    /// The SF Symbol that represents the area.
    var icon: String {
        switch self {
        case .home: "house"
        case .build: "shippingbox"
        case .server: "server.rack"
        case .news: "newspaper"
        case .logs: "text.alignleft"
        case .map: "map"
        case .library: "gamecontroller"
        case .account: "person.crop.circle"
        case .achievements: "trophy"
        case .rating: "chart.bar"
        }
    }
}
