import Foundation

/// Player skin model as reported by the core (`AssetsService`).
public enum SkinModel: Equatable, Sendable {
    case classic
    case slim
    case unspecified
}

/// A player skin fetched through the core (the launcher never loads
/// skin textures itself — see the architecture direction in handoff).
public struct PlayerSkin: Equatable, Sendable {
    /// Full skin-texture PNG bytes.
    public var png: Data
    public var model: SkinModel
    /// Cape texture PNG bytes, when the player has a cape.
    public var capePNG: Data?

    public init(png: Data, model: SkinModel, capePNG: Data? = nil) {
        self.png = png
        self.model = model
        self.capePNG = capePNG
    }
}
