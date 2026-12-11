import Foundation

/// The map endpoint as reported by the core (`MapService.GetMapEndpoint`).
///
/// `proxyURL` is a local loopback URL served by the core's map proxy;
/// the upstream address is never exposed to the client. When `enabled`
/// is false, `unavailableReason` carries the core's short reason code.
public struct MapEndpoint: Equatable, Sendable {
    public var enabled: Bool
    public var proxyURL: String
    public var unavailableReason: String

    public init(enabled: Bool, proxyURL: String, unavailableReason: String) {
        self.enabled = enabled
        self.proxyURL = proxyURL
        self.unavailableReason = unavailableReason
    }
}
