import AppKit
import UserNotifications

/// System integrations: notifications, the pasteboard, the Finder and URLs.
@MainActor
enum MacIntegration {
    /// Asks for notification permission.
    ///
    /// A bare `swift run` executable has no bundle identifier, and
    /// `UNUserNotificationCenter` traps without one, so the request is skipped
    /// outside a real app bundle.
    static func requestNotifications() {
        guard Bundle.main.bundleIdentifier != nil else { return }
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in }
    }

    /// Posts a local notification.
    ///
    /// - Parameters:
    ///   - title: The notification title.
    ///   - body: The notification body.
    static func notify(title: String, body: String) {
        guard Bundle.main.bundleIdentifier != nil else { return }

        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body

        let request = UNNotificationRequest(
            identifier: UUID().uuidString,
            content: content,
            trigger: nil
        )
        UNUserNotificationCenter.current().add(request)
    }

    /// Opens a URL in the default application.
    ///
    /// - Parameter url: The URL to open.
    static func open(_ url: URL) {
        NSWorkspace.shared.open(url)
    }

    /// Reveals a file or folder in Finder.
    ///
    /// - Parameter url: The item to select.
    static func reveal(_ url: URL) {
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    /// Copies text to the general pasteboard.
    ///
    /// - Parameter text: The text to copy.
    static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}
