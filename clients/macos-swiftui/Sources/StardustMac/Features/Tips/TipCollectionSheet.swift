import SwiftUI

/// The paged tip collection ("1 of 4"), modeled on the Tips app's
/// full-screen tip cards: big icon, headline, body text, chevron paging.
struct TipCollectionSheet: View {
    @Environment(\.dismiss) private var dismiss
    /// The current page index.
    @State private var page = 0

    /// All tips in presentation order.
    private static let tips: [(String, String)] = [
        (
            String(localized: "One-click play"),
            String(localized: "The big button on Home installs or launches your build. Keyboard shortcut: Command-Return.")
        ),
        (
            String(localized: "Mods live in Build"),
            String(localized: "Enable, disable and resolve conflicts per profile on the Build screen.")
        ),
        (
            String(localized: "Search logs with Regex"),
            String(localized: "Turn on Regex in the log viewer to search with regular expressions.")
        ),
        (
            String(localized: "Settings remember your place"),
            String(localized: "Settings reopen on the last pane. Memory, Java and network live in Game.")
        ),
    ]

    var body: some View {
        VStack(spacing: 16) {
            HStack {
                Text("Tips").font(.headline)
                Spacer()
                Text("\(page + 1) of \(Self.tips.count)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
            Spacer()
            Image(systemName: "lightbulb.fill")
                .font(.system(size: 44))
                .foregroundStyle(.tint)
                .accessibilityHidden(true)
            Text(Self.tips[page].0)
                .font(.title2.bold())
                .multilineTextAlignment(.center)
            Text(Self.tips[page].1)
                .font(.callout)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 380)
            Spacer()
            HStack {
                Button {
                    page -= 1
                } label: {
                    Image(systemName: "chevron.left")
                }
                .buttonStyle(.borderless)
                .disabled(page == 0)
                .accessibilityLabel(Text("Previous tip"))
                Spacer()
                HStack(spacing: 6) {
                    ForEach(Self.tips.indices, id: \.self) { index in
                        Circle()
                            .fill(index == page ? Color.primary : Color.secondary.opacity(0.4))
                            .frame(width: 7, height: 7)
                    }
                }
                Spacer()
                Button {
                    page += 1
                } label: {
                    Image(systemName: "chevron.right")
                }
                .buttonStyle(.borderless)
                .disabled(page == Self.tips.count - 1)
                .accessibilityLabel(Text("Next tip"))
            }
        }
        .padding(24)
        .frame(width: 520, height: 380)
    }
}
