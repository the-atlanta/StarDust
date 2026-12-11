import Foundation

/// Stable accessibility identifiers for UI automation (AXPress-by-id).
///
/// One namespace per screen (`home.*`, `build.*`, `logs.*`, `settings.*`,
/// `account.*`, `menubar.*`, `news.*`, `map.*`, `sidebar.*`). Identifiers
/// never change with localization or layout, so external agents and the
/// AX snapshot tests can find elements without coordinates or visible
/// text. Labels stay human-readable and localized; identifiers are for
/// machines. Where SwiftUI already exposes a native label (visible text,
/// icon+text buttons), no redundant accessibilityLabel is added — these
/// ids only make elements findable and pressable.
enum AccessibilityID {
    // Home
    static let homePlay = "home.play"
    static let homeInstall = "home.install"
    static let homeStop = "home.stop"
    static let homePlayersCard = "home.playersCard"
    static let homeModsCard = "home.modsCard"
    static let homeSeeAllPlayers = "home.seeAllPlayers"
    static let homeSeeAllMods = "home.seeAllMods"
    static let homeShowProgress = "home.showProgress"

    static func homePlayerRow(_ name: String) -> String { "home.playersRow.\(slug(name))" }
    static func homeModRow(_ name: String) -> String { "home.modsRow.\(slug(name))" }

    // Build
    static let buildProfilePicker = "build.profilePicker"
    static let buildSectionPicker = "build.sectionPicker"
    static let buildOpenFolder = "build.openFolder"
    static let buildSync = "build.sync"
    static let buildFilter = "build.filter"
    static let buildWarningBanner = "build.warningBanner"
    static let buildGameSettings = "build.gameSettings"

    static func buildProfile(_ profile: String) -> String { "build.profile.\(profile)" }
    static func buildTab(_ tab: String) -> String { "build.tab.\(tab)" }
    static func buildModToggle(_ name: String) -> String { "build.modToggle.\(slug(name))" }
    static func buildShaderAction(_ name: String) -> String { "build.shaderAction.\(slug(name))" }
    static func buildPackAction(_ name: String) -> String { "build.packAction.\(slug(name))" }
    static func buildDisableConflict(_ name: String) -> String { "build.disableConflict.\(slug(name))" }

    // Logs
    static let logsRegex = "logs.regex"
    static let logsSearch = "logs.search"
    static let logsSourceFilter = "logs.sourceFilter"
    static let logsLevelFilter = "logs.levelFilter"
    static let logsSortOrder = "logs.sortOrder"
    static let logsFollow = "logs.follow"
    static let logsRefresh = "logs.refresh"
    static let logsCopy = "logs.copy"
    static let logsFilterMenu = "logs.filterMenu"
    static let logsRetry = "logs.retry"
    static let logsProtocolFilter = "logs.protocolFilter"

    // Settings
    static let settingsGear = "settings.gear"

    static func settingsPane(_ pane: String) -> String { "settings.pane.\(pane)" }

    // Account (sidebar row + account window)
    static let accountRow = "account.row"
    static let accountPage = "account.page"
    static let accountName = "account.name"
    static let accountWardrobe = "account.wardrobe"
    static let accountNameField = "account.nameField"
    static let accountChoosePNG = "account.choosePNG"


    // Demo gate (startup, demo backends only)
    static let demoGateWindow = "demoGate.window"
    static let demoGateTitle = "demoGate.title"
    static let demoGateBody = "demoGate.body"
    static let demoGateContinue = "demoGate.continue"
    static let demoGateQuit = "demoGate.quit"

    // Achievements tab
    static let achievementsTab = "achievements.tab"
    static let achievementsSort = "achievements.sort"
    static func achievementsRow(_ id: String) -> String { "achievements.row.\(id)" }
    static func achievementsLockedChip(_ id: String) -> String { "achievements.lockedChip.\(id)" }

    // Settings: version (always) + developer dump (Developer mode only)
    static let settingsVersion = "settings.version"
    static let settingsDeveloperToggle = "settings.developerToggle"
    static let settingsDevText = "settings.devText"
    static let settingsDevCopy = "settings.devCopy"

    // Demo subtitle (calm "Demo mode" line under the page title)
    static let demoSubtitle = "demo.subtitle"
    static let homeCancel = "home.cancel"

    // Achievements detail sheet
    static let achievementsDetailWindow = "achievements.detail.window"
    static let achievementsDetailTitle = "achievements.detail.title"
    static let achievementsDetailDescription = "achievements.detail.description"
    static let achievementsDetailTier = "achievements.detail.tier"
    static let achievementsDetailCategory = "achievements.detail.category"
    static let achievementsDetailCriteria = "achievements.detail.criteria"
    static let achievementsDetailParent = "achievements.detail.parent"
    static func achievementsDetailReward(_ id: String) -> String { "achievements.detail.reward.\(id)" }
    static let achievementsDetailProgress = "achievements.detail.progress"
    static let achievementsDetailUnlocked = "achievements.detail.unlocked"
    static let achievementsDetailClose = "achievements.detail.close"

    // Core-down splash
    static let coreDownTitle = "coreDown.title"
    static let coreDownStatus = "coreDown.status"
    static let coreDownRetry = "coreDown.retry"
    static let coreDownDebugLog = "coreDown.debugLog"
    static let coreDownInstall = "coreDown.install"
    static let coreDownDiagnostics = "coreDown.diagnostics"
    static let coreDownTraceToggle = "coreDown.traceToggle"
    static let coreDownTraceText = "coreDown.traceText"
    static let coreDownTraceCopy = "coreDown.traceCopy"
    static let coreDownConnecting = "coreDown.connecting"
    static let coreDownConnected = "coreDown.connected"
    static let coreDownCancel = "coreDown.cancel"
    static let coreDownForceReload = "coreDown.forceReload"
    static let coreDownDecline = "coreDown.decline"

    // Auth gate
    static let authUsername = "auth.username"
    static let authPassword = "auth.password"
    static let authSubmit = "auth.submit"
    static let authToggleMode = "auth.toggleMode"
    static let authTelegramSubmit = "auth.telegramSubmit"
    static let authTelegramStatus = "auth.telegramStatus"
    static let accountSignOut = "account.signOut"
    static let accountTelegramLink = "account.telegramLink"
    static let accountTelegramCommand = "account.telegramCommand"
    static let accountTelegramLinked = "account.telegramLinked"
    static let ratingBoard = "rating.board"
    static func ratingRow(_ name: String) -> String { "rating.row.\(name)" }
    static let authCode = "auth.code"
    static let authCodeSubmit = "auth.codeSubmit"

    static let logsBack = "logs.back"
    static let toastClose = "toast.close"
    static let notificationsBell = "notifications.bell"
    static let notificationsPanel = "notifications.panel"
    static let notificationsClose = "notifications.close"

    // Progress window
    static let progressTitle = "progress.title"
    static let progressStage = "progress.stage"
    static let progressBar = "progress.bar"
    static let progressCancel = "progress.cancel"
    static let progressClose = "progress.close"
    static let progressRetry = "progress.retry"

    // Menu bar extra
    static let menubarExtra = "menubar.extra"
    static let menubarOpen = "menubar.open"
    static let menubarPlay = "menubar.play"
    static let menubarInstall = "menubar.install"
    static let menubarStop = "menubar.stop"
    static let menubarCancel = "menubar.cancel"
    static let menubarSettings = "menubar.settings"
    static let menubarQuit = "menubar.quit"

    // News
    static let newsMarkAllRead = "news.markAllRead"
    static let newsBack = "news.back"

    static func newsRow(_ title: String) -> String { "news.row.\(slug(title))" }

    // Map
    static let mapRefresh = "map.refresh"
    static let mapRetry = "map.retry"
    static let mapOpenBrowser = "map.openBrowser"

    // Server
    static let serverSelector = "server.selector"
    static let serverRefresh = "server.refresh"
    static let serverOpenMap = "server.openMap"
    static let serverRetry = "server.retry"

    // Sidebar + toolbar
    static func sidebarRow(_ route: String) -> String { "sidebar.row.\(route)" }
    static let toolbarMore = "toolbar.more"

    /// Lowercase, hyphenated, ASCII-only slug for dynamic identifiers.
    static func slug(_ name: String) -> String {
        let lowered = name.lowercased()
        var result = ""
        var lastWasDash = true
        for scalar in lowered.unicodeScalars {
            if CharacterSet.alphanumerics.contains(scalar), scalar.value < 128 {
                result.append(Character(scalar))
                lastWasDash = false
            } else if !lastWasDash {
                result.append("-")
                lastWasDash = true
            }
        }
        while result.hasSuffix("-") { result.removeLast() }
        return result.isEmpty ? "item" : result
    }
}
