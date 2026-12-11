import SwiftUI

/// The newest post on Home; opens the News screen.
struct LatestNewsRow: View {
    @Environment(AppState.self) private var app

    var body: some View {
        if let item = app.news.first {
            Button { app.route = .news } label: {
                HStack(spacing: 10) {
                    Image(systemName: "newspaper")
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(item.title).font(.headline).lineLimit(1)
                        Text(NewsView.excerpt(of: item.body))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 8)
                    Text(item.date).font(.caption).foregroundStyle(.tertiary)
                }
                .padding(12)
                .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }
}
