import Foundation

/// The panes of the settings window, in toolbar order.
enum SettingsPane: String, CaseIterable, Identifiable {
    case game
    case interface
    case account
    case logs
    case about

    var id: String { rawValue }

    /// The localized pane title.
    var title: String {
        switch self {
        case .game: String(localized: "Game")
        case .interface: String(localized: "Interface")
        case .account: String(localized: "Account")
        case .logs: String(localized: "Logs")
        case .about: String(localized: "About")
        }
    }

    /// The SF Symbol of the pane's toolbar item.
    var icon: String {
        switch self {
        case .game: "gamecontroller"
        case .interface: "paintbrush"
        case .account: "person.crop.circle"
        case .logs: "text.alignleft"
        case .about: "info.circle"
        }
    }
}
