import Foundation

/// A transient confirmation shown at the bottom of the window.
struct ToastMessage: Identifiable, Equatable, Sendable {
    let id = UUID()
    /// The localized message.
    let text: String
    /// An SF Symbol shown next to the message.
    var icon: String = "checkmark.circle.fill"
}
