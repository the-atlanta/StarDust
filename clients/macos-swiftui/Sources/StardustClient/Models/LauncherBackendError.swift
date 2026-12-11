import Foundation

/// Errors that a ``LauncherBackend`` reports to its caller.
public enum LauncherBackendError: LocalizedError, Equatable, Sendable {
    /// The local core could not be reached.
    case unavailable
    /// The core does not implement the requested operation yet.
    case unsupported
    /// The core reported a failure; the text is the core's own error
    /// (code/phase), shown to the user verbatim.
    case core(String)

    public var errorDescription: String? {
        switch self {
        case .unavailable:
            stardustLocalized("The local Stardust core is unavailable.")
        case .unsupported:
            stardustLocalized("The core does not support this operation yet.")
        case .core(let message):
            message
        }
    }
}
