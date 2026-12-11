import SwiftUI

/// A contextual tip card, shown over or above the feature it explains.
///
/// Dismissal is the caller's job (usually an `@AppStorage` seen flag), so a
/// tip appears once and then stays gone. Cards use the window material so
/// they read as popovers rather than permanent chrome.
struct TipCardView: View {
    /// The tip headline.
    let title: String
    /// The tip body text.
    let text: String
    /// Optional secondary action (for example "Show all tips").
    var onShowAll: (() -> Void)?
    /// Dismisses the tip for good.
    var onDismiss: () -> Void

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "lightbulb.fill")
                .foregroundStyle(.tint)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(.headline)
                Text(text)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                if let onShowAll {
                    Button("Show all tips", action: onShowAll)
                        .buttonStyle(.plain)
                        .foregroundStyle(.tint)
                        .font(.callout)
                }
            }
            Spacer(minLength: 0)
            Button {
                onDismiss()
            } label: {
                Image(systemName: "xmark")
                    .font(.caption.weight(.semibold))
            }
            .buttonStyle(.plain)
            .help("Dismiss")
            .accessibilityLabel(Text("Dismiss"))
        }
        .padding(14)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.separator, lineWidth: 0.5))
        .shadow(color: .black.opacity(0.18), radius: 10, y: 3)
        .accessibilityElement(children: .contain)
    }
}
