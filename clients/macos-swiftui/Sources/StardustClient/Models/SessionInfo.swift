import Foundation

/// The core's current session state (`AuthService.GetSession`).
/// Tokens never appear here by construction (the protocol has no
/// token fields in session responses).
public struct SessionInfo: Equatable, Sendable {
    public var authenticated: Bool
    public var username: String?
    public var profileID: String?
    public var banned: Bool

    public init(authenticated: Bool, username: String? = nil, profileID: String? = nil, banned: Bool = false) {
        self.authenticated = authenticated
        self.username = username
        self.profileID = profileID
        self.banned = banned
    }

    /// No session (never signed in, or signed out).
    public static let anonymous = SessionInfo(authenticated: false)
}
