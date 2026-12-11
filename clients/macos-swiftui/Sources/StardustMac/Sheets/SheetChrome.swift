import SwiftUI

/// A modal sheet with a title bar, content and an action footer.
///
/// The chrome keeps every sheet in the app visually consistent: a bar-style
/// header with an optional subtitle, the content, and a bar-style footer whose
/// primary button sits on the trailing edge.
struct SheetChrome<Content: View, Footer: View>: View {
    private let title: String
    private let subtitle: String?
    private let content: Content
    private let footer: Footer

    /// Creates a sheet.
    ///
    /// - Parameters:
    ///   - title: The localized sheet title.
    ///   - subtitle: An optional localized subtitle.
    ///   - content: The sheet body.
    ///   - footer: The trailing action buttons, including any leading cancel button.
    init(
        title: String,
        subtitle: String? = nil,
        @ViewBuilder content: () -> Content,
        @ViewBuilder footer: () -> Footer
    ) {
        self.title = title
        self.subtitle = subtitle
        self.content = content()
        self.footer = footer()
    }

    var body: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.headline)
                if let subtitle {
                    Text(subtitle).font(.caption).foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 20)
            .padding(.vertical, 12)
            .background(.bar)

            content

            HStack(spacing: 10) {
                Spacer()
                footer
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 12)
            .background(.bar)
        }
    }
}
