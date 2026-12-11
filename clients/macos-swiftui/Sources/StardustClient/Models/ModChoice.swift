/// One optional file of the managed build the player may turn on or off.
public struct ModChoice: Sendable, Equatable, Hashable, Identifiable {
    /// The folder of the game directory the file belongs to.
    public enum Folder: String, Sendable, CaseIterable {
        case mods, shaderpacks, resourcepacks
    }

    /// The display name (file name without extension).
    public let id: String
    public let enabled: Bool
    public let folder: Folder
    /// The core's identifier, used to change the choice.
    public let modID: String

    /// Name and version from the mod's own metadata, when known.
    public let name: String
    public let version: String

    public init(
        id: String, enabled: Bool, folder: Folder = .mods, modID: String? = nil,
        name: String = "", version: String = ""
    ) {
        self.name = name.isEmpty ? id : name
        self.version = version
        self.id = id
        self.enabled = enabled
        self.folder = folder
        self.modID = modID ?? id
    }
}
