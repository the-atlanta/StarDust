import SwiftUI

/// The command palette: every frequent action behind one search field.
struct CommandPalette: View {
    @Environment(AppState.self) private var app
    @Environment(\.dismiss) private var dismiss

    /// One command row.
    private struct Item: Identifiable {
        let id = UUID()
        let title: String
        let icon: String
        let action: @MainActor () -> Void
    }

    @State private var query = ""
    @FocusState private var isFocused: Bool

    private var items: [Item] {
        var result: [Item] = [
            Item(title: String(localized: "Play"), icon: "play.fill") { app.play() },
            Item(title: String(localized: "Build"), icon: "shippingbox") { app.route = .build },
            Item(title: String(localized: "News"), icon: "newspaper") { app.route = .news },
            Item(title: String(localized: "Logs"), icon: "text.alignleft") { app.route = .logs },
        ]
        if app.isMock {
            result.append(contentsOf: [
                Item(title: String(localized: "Server"), icon: "server.rack") { app.route = .server },
                Item(title: String(localized: "Change Skin"), icon: "paintbrush") { app.activeSheet = .skin },
                Item(title: String(localized: "Crash History"), icon: "exclamationmark.triangle") { app.activeSheet = .crashHistory },
                Item(title: String(localized: "Check for Updates"), icon: "arrow.triangle.2.circlepath") { app.checkUpdates() },
            ])
        }
        if app.launchState.isBusy || app.launchState.isRunning {
            result.insert(Item(title: String(localized: "Stop Game"), icon: "stop.fill") { app.stop() }, at: 1)
        }
        return result
    }

    private var filtered: [Item] {
        guard !query.isEmpty else { return items }
        return items.filter { $0.title.localizedCaseInsensitiveContains(query) }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                TextField("Command or section…", text: $query)
                    .textFieldStyle(.plain)
                    .focused($isFocused)
                    .onSubmit { run(filtered.first) }
                Text("esc")
                    .font(.caption2.monospaced())
                    .foregroundStyle(.tertiary)
            }
            .padding(12)

            Divider()

            List(filtered) { item in
                Button {
                    run(item)
                } label: {
                    Label(item.title, systemImage: item.icon)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            .listStyle(.inset)
            .overlay {
                if filtered.isEmpty {
                    ContentUnavailableView("No Results", systemImage: "magnifyingglass")
                }
            }
        }
        .frame(width: 400, height: 320)
        .onAppear { isFocused = true }
        .onExitCommand { dismiss() }
    }

    /// Dismisses the palette, then runs the command.
    ///
    /// The short pause lets the sheet close before a command opens another
    /// one, as the HIG requires one sheet at a time.
    private func run(_ item: Item?) {
        guard let item else { return }
        dismiss()
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(150))
            item.action()
        }
    }
}
