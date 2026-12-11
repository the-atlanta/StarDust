import SwiftUI

/// A short-lived capsule with a symbol and a message.
///
/// The toast floats above the content area and never takes focus. VoiceOver
/// announces it as static text when it appears.
struct ToastView: View {
    let toast: ToastMessage
    /// When set, a close (x) button dismisses the toast immediately.
    var onClose: (() -> Void)?

    var body: some View {
        HStack(spacing: 8) {
            Label(toast.text, systemImage: toast.icon)
            if let onClose {
                Button(action: onClose) {
                    Image(systemName: "xmark")
                        .font(.caption2.weight(.bold))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Dismiss"))
                .accessibilityIdentifier(AccessibilityID.toastClose)
            }
        }
        .font(.callout)
        .padding(.horizontal, 14)
        .padding(.vertical, 9)
        .background(.regularMaterial, in: Capsule())
        .overlay(Capsule().strokeBorder(.separator))
        .shadow(radius: 12, y: 4)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isStaticText)
    }
}
