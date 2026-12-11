import Foundation

/// Demo account: a fixed profile; changes succeed without leaving the app.
extension MockLauncherBackend {

    public func accountProfile() async throws -> AccountProfile {
        AccountProfile(
            username: sessionUsername ?? "Nikki", uuid: "00000000000000000000000000000000",
            badges: [.init(id: 1, emoji: "★", label: "Star", color: "#ff7ad9"),
                     .init(id: 2, emoji: "♥", label: "Heart", color: "#ff5f6d")],
            gradients: [.init(id: 1, label: "Dusk", start: "#ff7ad9", end: "#8f6bff"),
                        .init(id: 2, label: "Mint", start: "#5ef2c2", end: "#3da5ff")],
            activeBadgeID: 1, activeGradientID: 1, playtimeSeconds: 770_400)
    }

    public func setNameStyle(badgeID: Int?, gradientID: Int?) async throws {}
    public func changeUsername(_ name: String) async throws { sessionUsername = name }
    public func changePassword(current: String, new: String) async throws {}
    public func unlinkTelegram(password: String) async throws {}
    public func deleteAccount(password: String) async throws { sessionUsername = nil }
    public func uploadSkin(png: Data, slim: Bool) async throws {}
    public func importSkin(source: String, keepSynced: Bool) async throws {}
}
