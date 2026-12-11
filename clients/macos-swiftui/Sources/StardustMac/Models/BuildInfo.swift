/// A summary of the managed build for the build screen.
struct BuildInfo: Equatable, Sendable {
    /// The build name.
    var name: String
    /// The launcher build version.
    var version: String
    /// The Minecraft version.
    var minecraft: String
    /// The mod loader and its version.
    var loader: String
    /// How many mods the build contains.
    var modCount: Int
    /// The total download size, formatted for display.
    var size: String
}
