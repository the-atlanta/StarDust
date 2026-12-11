import StardustClient

extension AppState {

    /// Fetches achievements during connect. Best-effort: any failure
    /// leaves the result nil (tab hidden live, visible in demo) and is
    /// logged — the tab must never block the main UI.
    func fetchAchievements() async {
        do {
            achievementsResult = try await backend.achievements()
            ClientLogStore.shared.append(
                source: .launcher, level: .info, target: "app",
                message: "achievements source=\(achievementsResult?.sourceDescription ?? "?")")
        } catch {
            achievementsResult = nil
            ClientLogStore.shared.append(
                source: .launcher, level: .warn, target: "app",
                message: "achievements unavailable: \(Self.humanErrorText(error))")
        }
        // A live session whose source just became unavailable must not
        // stay parked on a now-hidden tab.
        if route == .achievements, !achievementsTabVisible {
            route = .home
        }
    }
}

extension AchievementsResult {
    /// Short log-friendly source label.
    var sourceDescription: String {
        switch source {
        case .demo: "demo"
        case .server: "server"
        case .unavailable: "unavailable"
        }
    }
}
