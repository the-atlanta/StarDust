import Foundation

/// Errors raised while compiling or running a log search pattern.
public enum LogSearchError: LocalizedError, Equatable, Sendable {
    /// The PCRE2 pattern did not compile.
    ///
    /// `offset` is the byte offset in the pattern where compilation stopped.
    case invalidPattern(offset: Int, message: String)

    /// The pattern exceeded the time, match, depth or heap budget.
    case resourceLimit

    /// PCRE2 failed for a reason other than no match or a limit.
    case matchingFailed

    public var errorDescription: String? {
        switch self {
        case let .invalidPattern(offset, message):
            stardustLocalized("PCRE2 error at byte \(offset): \(message)")
        case .resourceLimit:
            stardustLocalized("The PCRE2 pattern is too expensive. Try a simpler expression.")
        case .matchingFailed:
            stardustLocalized("The PCRE2 search could not be completed.")
        }
    }
}
