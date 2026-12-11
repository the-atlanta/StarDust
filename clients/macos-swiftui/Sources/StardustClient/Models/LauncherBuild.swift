import Foundation

/// A Minecraft build (instance) managed by the Stardust core.
public struct LauncherBuild: Sendable, Equatable, Hashable {
    /// The display name of the build, such as `Stardust`.
    public let name: String
    /// The launcher build version, such as `0.4.9`.
    public let version: String
    /// The Minecraft version the build targets, such as `1.21.1`.
    public let minecraft: String
    /// The mod loader and its version, such as `NeoForge 21.1.234`.
    public let loader: String
    /// Whether the build files are present on disk.
    public var installed: Bool
    /// Whether the game is currently running from this build.
    public var running: Bool
    /// The folder that contains the build, when the core has reported one.
    public let folder: URL?
    /// Non-fatal launch warnings reported by the core (e.g. incompatible
    /// mods). Shown verbatim; they never block a launch.
    public var warnings: [String]

    /// Creates a build description.
    ///
    /// - Parameters:
    ///   - name: The display name of the build.
    ///   - version: The launcher build version.
    ///   - minecraft: The Minecraft version the build targets.
    ///   - loader: The mod loader and its version.
    ///   - installed: Whether the build files are present on disk.
    ///   - running: Whether the game is currently running.
    ///   - folder: The folder that contains the build, if known.
    ///   - warnings: Non-fatal warnings reported by the core, shown verbatim.
    public init(
        name: String,
        version: String,
        minecraft: String,
        loader: String,
        installed: Bool = false,
        running: Bool = false,
        folder: URL? = nil,
        warnings: [String] = []
    ) {
        self.name = name
        self.version = version
        self.minecraft = minecraft
        self.loader = loader
        self.installed = installed
        self.running = running
        self.folder = folder
        self.warnings = warnings
    }
}
