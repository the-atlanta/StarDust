import Foundation
import Observation

/// User preferences persisted in the app's defaults.
///
/// The store is the single writer for preferences that outlive a window and is
/// observed by views through the Observation framework. `UserDefaults` is
/// injectable, so tests can use an isolated suite instead of the real domain.
@MainActor
@Observable
final class LauncherPreferences {
    /// The Java runtime the core should use.
    enum JavaProvider: String, CaseIterable, Identifiable, Sendable {
        case automatic
        case temurin
        case corretto
        case microsoft
        case zulu
        case system
        case custom

        var id: String { rawValue }

        /// The localized menu title.
        var title: String {
            switch self {
            case .automatic: String(localized: "Automatic")
            case .temurin: String(localized: "Temurin")
            case .corretto: String(localized: "Corretto")
            case .microsoft: String(localized: "Microsoft")
            case .zulu: String(localized: "Zulu")
            case .system: String(localized: "System Java")
            case .custom: String(localized: "Custom Path…")
            }
        }
    }

    /// How launcher downloads reach the network.
    enum ProxyMode: String, CaseIterable, Identifiable, Sendable {
        case builtIn
        case socks5
        case system
        case none

        var id: String { rawValue }

        /// The localized menu title.
        var title: String {
            switch self {
            case .builtIn: String(localized: "Built-in")
            case .socks5: String(localized: "SOCKS5")
            case .system: String(localized: "System Proxy")
            case .none: String(localized: "No Proxy")
            }
        }
    }

    /// The defaults keys owned by the store.
    private enum Key {
        static let memoryGB = "game.memoryGB"
        static let javaProvider = "game.javaProvider"
        static let customJavaPath = "game.customJavaPath"
        static let jvmArguments = "game.jvmArguments"
        static let proxyMode = "game.proxyMode"
        static let downloadConcurrency = "game.downloadConcurrency"
        static let followsLog = "logs.follows"
        static let autoUpdate = "update.automatic"
        static let betaUpdates = "update.betaChannel"
        static let developerMode = "developer.mode"

        static let all = [
            memoryGB, javaProvider, customJavaPath, jvmArguments, proxyMode, downloadConcurrency,
            followsLog, autoUpdate, betaUpdates, developerMode,
        ]
    }

    private let defaults: UserDefaults

    /// Memory given to Minecraft, in gigabytes.
    var memoryGB: Double { didSet { defaults.set(memoryGB, forKey: Key.memoryGB) } }
    /// The Java runtime to use.
    var javaProvider: JavaProvider { didSet { defaults.set(javaProvider.rawValue, forKey: Key.javaProvider) } }
    /// The Java executable path used when the provider is `.custom`.
    var customJavaPath: String { didSet { defaults.set(customJavaPath, forKey: Key.customJavaPath) } }
    /// Extra JVM arguments for the Custom profile (one line, space-separated).
    var jvmArguments: String { didSet { defaults.set(jvmArguments, forKey: Key.jvmArguments) } }
    /// How downloads reach the network.
    var proxyMode: ProxyMode { didSet { defaults.set(proxyMode.rawValue, forKey: Key.proxyMode) } }
    /// How many files the core may download at once.
    var downloadConcurrency: Int { didSet { defaults.set(downloadConcurrency, forKey: Key.downloadConcurrency) } }
    /// Whether the log viewer follows new lines.
    var followsLog: Bool { didSet { defaults.set(followsLog, forKey: Key.followsLog) } }
    /// Whether the launcher checks for updates automatically.
    var autoUpdate: Bool { didSet { defaults.set(autoUpdate, forKey: Key.autoUpdate) } }
    /// Whether the beta update channel is used.
    var betaUpdates: Bool { didSet { defaults.set(betaUpdates, forKey: Key.betaUpdates) } }
    /// Whether developer metadata (Settings dump, Logs Protocol source)
    /// is shown. Persisted; showing it never changes any data.
    var developerMode: Bool { didSet { defaults.set(developerMode, forKey: Key.developerMode) } }

    /// Creates the store and loads its values.
    ///
    /// - Parameter defaults: The defaults domain to read and write.
    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        defaults.register(defaults: [
            Key.memoryGB: 6.0,
            Key.javaProvider: JavaProvider.automatic.rawValue,
            Key.customJavaPath: "",
            Key.jvmArguments: "",
            Key.proxyMode: ProxyMode.builtIn.rawValue,
            Key.downloadConcurrency: 8,
            Key.followsLog: true,
            Key.autoUpdate: true,
            Key.betaUpdates: false,
            Key.developerMode: false,
        ])
        memoryGB = defaults.double(forKey: Key.memoryGB)
        javaProvider = JavaProvider(rawValue: defaults.string(forKey: Key.javaProvider) ?? "") ?? .automatic
        customJavaPath = defaults.string(forKey: Key.customJavaPath) ?? ""
        jvmArguments = defaults.string(forKey: Key.jvmArguments) ?? ""
        proxyMode = ProxyMode(rawValue: defaults.string(forKey: Key.proxyMode) ?? "") ?? .builtIn
        downloadConcurrency = defaults.integer(forKey: Key.downloadConcurrency)
        followsLog = defaults.bool(forKey: Key.followsLog)
        autoUpdate = defaults.bool(forKey: Key.autoUpdate)
        betaUpdates = defaults.bool(forKey: Key.betaUpdates)
        developerMode = defaults.bool(forKey: Key.developerMode)
    }

    /// Removes every stored preference and restores the defaults.
    func reset() {
        for key in Key.all { defaults.removeObject(forKey: key) }
        memoryGB = 6
        javaProvider = .automatic
        customJavaPath = ""
        jvmArguments = ""
        proxyMode = .builtIn
        downloadConcurrency = 8
        followsLog = true
        autoUpdate = true
        betaUpdates = false
        developerMode = false
    }
}
