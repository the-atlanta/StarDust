/// Launcher preferences owned by the core.
public struct LauncherSettings: Equatable, Sendable {
    /// Whether the core may derive colors from the build artwork.
    public var dynamicColor: Bool
    /// Whether the legacy (Slint-era) design should be shown.
    public var legacyDesign: Bool
    /// Whether interface animations are enabled.
    public var animations: Bool
    /// Maximum number of files downloaded in parallel by the core.
    public var downloadConcurrency: UInt32
    /// Whether disabled optional mods are pre-downloaded in the background.
    public var preloadDisabledMods: Bool
    /// JVM garbage collector selection (`g1gc`/`zgc`/`shenandoah`/`parallel`).
    public var jvmCollector: String
    /// JVM memory preset (`balanced`/`performance`/`memorysaver`).
    public var jvmPreset: String
    /// Custom JVM arguments validated by the core policy.
    public var jvmCustomArgs: [String]
    /// Signed update channel (`stable`/`beta`/`canary`).
    public var updateChannel: String

    /// Creates a settings snapshot.
    ///
    /// - Parameters:
    ///   - dynamicColor: Whether colors may follow the build artwork.
    ///   - legacyDesign: Whether to show the legacy design.
    ///   - animations: Whether interface animations are enabled.
    ///   - downloadConcurrency: Parallel download limit used by the core.
    ///   - preloadDisabledMods: Whether disabled optional mods are pre-downloaded.
    public init(
        dynamicColor: Bool = true,
        legacyDesign: Bool = false,
        animations: Bool = true,
        downloadConcurrency: UInt32 = 4,
        preloadDisabledMods: Bool = false,
        jvmCollector: String = "g1gc",
        jvmPreset: String = "balanced",
        jvmCustomArgs: [String] = [],
        updateChannel: String = "stable"
    ) {
        self.dynamicColor = dynamicColor
        self.legacyDesign = legacyDesign
        self.animations = animations
        self.downloadConcurrency = downloadConcurrency
        self.preloadDisabledMods = preloadDisabledMods
        self.jvmCollector = jvmCollector
        self.jvmPreset = jvmPreset
        self.jvmCustomArgs = jvmCustomArgs
        self.updateChannel = updateChannel
    }
}

/// A partial update for ``LauncherSettings``.
///
/// Fields left as `nil` keep their stored value in the core, so two
/// independent controls can update settings without overwriting each other.
public struct LauncherSettingsPatch: Sendable, Equatable {
    /// The new value for ``LauncherSettings/dynamicColor``, if changing.
    public var dynamicColor: Bool?
    /// The new value for ``LauncherSettings/legacyDesign``, if changing.
    public var legacyDesign: Bool?
    /// The new value for ``LauncherSettings/animations``, if changing.
    public var animations: Bool?
    /// The new parallel download limit, or `nil` to keep it.
    public var downloadConcurrency: UInt32?
    /// The new preload-disabled-mods value, or `nil` to keep it.
    public var preloadDisabledMods: Bool?
    /// The new JVM collector selection, or `nil` to keep it.
    public var jvmCollector: String?
    /// The new JVM preset, or `nil` to keep it.
    public var jvmPreset: String?
    /// The new custom JVM args; empty means keep (repeated has no presence).
    public var jvmCustomArgs: [String] = []
    /// The new update channel, or `nil` to keep it.
    public var updateChannel: String?

    /// Creates a patch.
    ///
    /// - Parameters:
    ///   - dynamicColor: The new dynamic-color value, or `nil` to keep it.
    ///   - legacyDesign: The new legacy-design value, or `nil` to keep it.
    ///   - animations: The new animations value, or `nil` to keep it.
    ///   - downloadConcurrency: The new download limit, or `nil` to keep it.
    ///   - preloadDisabledMods: The new preload value, or `nil` to keep it.
    public init(
        dynamicColor: Bool? = nil,
        legacyDesign: Bool? = nil,
        animations: Bool? = nil,
        downloadConcurrency: UInt32? = nil,
        preloadDisabledMods: Bool? = nil,
        jvmCollector: String? = nil,
        jvmPreset: String? = nil,
        jvmCustomArgs: [String] = [],
        updateChannel: String? = nil
    ) {
        self.dynamicColor = dynamicColor
        self.legacyDesign = legacyDesign
        self.animations = animations
        self.downloadConcurrency = downloadConcurrency
        self.preloadDisabledMods = preloadDisabledMods
        self.jvmCollector = jvmCollector
        self.jvmPreset = jvmPreset
        self.jvmCustomArgs = jvmCustomArgs
        self.updateChannel = updateChannel
    }
}
