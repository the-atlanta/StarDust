import Foundation
import StardustClient
import SwiftUI

extension AppState {

    /// Floating-toast lifetime before it slides away into the
    /// notifications panel (owner-settled at ~2.5s).
    static let toastFloatSeconds: Double = 2.5

    func toast(_ text: String, icon: String = "checkmark.circle.fill") {
        let message = ToastMessage(text: text, icon: icon)
        toastMessage = message
        appendNotification(AppNotification(text: text, icon: icon))
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(Self.toastFloatSeconds))
            guard let self else { return }
            if self.toastMessage?.id == message.id {
                self.toastMessage = nil
            }
        }
    }

    /// Uploads recent local GUI/protocol log entries to the core
    /// (which redacts and forwards them to backend telemetry).
    /// Best-effort: failures only update the dev-dump state.
    func ingestClientLogs() async {
        let recent = ClientLogStore.shared.entries()
            .filter { $0.source == .launcher || $0.source == .protocol }
            .suffix(100)
        guard !recent.isEmpty else { return }
        do {
            let accepted = try await backend.ingestClientLogs(Array(recent))
            logIngestState = "sent \(accepted)"
        } catch {
            logIngestState = "failed"
            ClientLogStore.shared.append(
                source: .protocol, level: .warn, target: "core",
                message: "log ingest failed: \(Self.humanErrorText(error))")
        }
    }

    /// Reports a successfully finished operation.
    func notifyFinished(_ state: LaunchState) {
        switch state {
        case .downloading: toast(String(localized: "Build installed"))
        case .launching: toast(String(localized: "Game started"), icon: "play.circle.fill")
        case .preparing: toast(String(localized: "Game stopped"), icon: "stop.circle")
        default: break
        }
    }

    /// Appends an inbox record (unread badge increments).
    func appendNotification(_ note: AppNotification) {
        notifications.insert(note, at: 0)
        if notifications.count > 20 {
            notifications = Array(notifications.prefix(20))
        }
        unreadNotificationCount += 1
    }
}
