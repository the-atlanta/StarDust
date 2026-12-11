/// The version of the local core and of the protocol it speaks.
public struct CoreVersion: Equatable, Sendable, Hashable {
    /// The core's own version string.
    public let core: String
    /// The version of the `stardust.core.v1` protocol.
    public let protocolVersion: String
    /// Whether the core is serving fixture/demo data instead of real data.
    public let demoMode: Bool

    /// Creates a version description.
    ///
    /// - Parameters:
    ///   - core: The core's own version.
    ///   - protocolVersion: The protocol version the core implements.
    ///   - demoMode: Whether the core reports demo mode.
    public init(core: String, protocolVersion: String, demoMode: Bool = false) {
        self.core = core
        self.protocolVersion = protocolVersion
        self.demoMode = demoMode
    }
}
