import StardustClient
import SwiftUI

/// The log viewer: searchable, filterable game and launcher output.
struct LogsView: View {
    @Environment(AppState.self) private var app
    @Environment(LauncherPreferences.self) private var preferences
    @State private var model = LogsModel()
    /// The entry shown in the Console-style detail panel, if selected.
    @State private var selectedEntry: LauncherLogEntry?

    var body: some View {
        @Bindable var model = model

        VStack(spacing: 0) {
            if let loadError = model.loadError {
                coreUnavailableBanner(loadError)
                Divider()
            }
            if model.hasCurrentOutput, let error = model.searchError {
                Label(error, systemImage: "exclamationmark.triangle")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .font(.callout)
                    .padding(10)
                Divider()
            }
            // Fill the height: banner stays on top, filters at bottom.
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            if let selectedEntry {
                Divider()
                detailPanel(selectedEntry)
            }
            Divider()
            controls
        }
        // No identifier on this container: in a searchable hierarchy it
        // would overwrite the child controls' own identifiers.
        .searchable(text: $model.query.pattern, placement: .toolbar, prompt: Text("Search logs"))
        .toolbar {
            ToolbarItem {
                regexToolbarControl
            }
        }
        // Protocol entries keep being recorded either way; without
        // Developer mode the source is simply not offered.
        .onChange(of: preferences.developerMode) { _, enabled in
            if !enabled, model.query.source == .protocol { model.query.source = nil }
        }
        .task(id: model.reloadToken) { await model.load(from: app.backend) }
        // Live tail: Follow re-reads core/game lines; with the core
        // down only the local lines (probe retries) are appended.
        .task(id: model.loadError == nil ? 0 : 1) {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                if Task.isCancelled { break }
                if preferences.followsLog, model.loadError == nil { await model.refresh(from: app.backend) } else { model.refreshLocalEntries() }
            }
        }
        .task(id: model.request) { await model.updateOutput() }
    }

    /// The Regex control for the toolbar (variants 1, 2 and 4; variants 3
    /// and 5 live in the filter bar below).
    @ViewBuilder
    private var regexToolbarControl: some View {
        switch app.regexVariant {
        case 2:
            if model.query.mode == .pcre2 {
                Button { regexBinding.wrappedValue.toggle() } label: {
                    Image(systemName: "chevron.left.forwardslash.chevron.right")
                }
                .buttonStyle(.borderedProminent)
                .accessibilityIdentifier(AccessibilityID.logsRegex).help("Regex").accessibilityLabel(Text("Regex"))
            } else {
                Button { regexBinding.wrappedValue.toggle() } label: {
                    Image(systemName: "chevron.left.forwardslash.chevron.right")
                }
                .buttonStyle(.bordered)
                .accessibilityIdentifier(AccessibilityID.logsRegex).help("Regex").accessibilityLabel(Text("Regex"))
            }
        case 4:
            Picker("Regex", selection: regexBinding) {
                Text("Text").tag(false)
                Text("Regex").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .accessibilityIdentifier(AccessibilityID.logsRegex)
            .frame(width: 150)
            .help("Interpret the search as a PCRE2 regular expression")
        case 3, 5:
            EmptyView()
        default:
            Toggle("Regex", isOn: regexBinding)
                .toggleStyle(.checkbox)
                .accessibilityIdentifier(AccessibilityID.logsRegex)
                .help("Interpret the search as a PCRE2 regular expression")
        }
    }

    /// Variant 3: a pill chip in the filter bar.
    private var regexChip: some View {
        let isOn = model.query.mode == .pcre2
        return Button {
            regexBinding.wrappedValue.toggle()
        } label: {
            HStack(spacing: 4) {
                if isOn {
                    Image(systemName: "checkmark")
                        .font(.caption2.weight(.bold))
                }
                Text("Regex")
            }
            .font(.caption.weight(.semibold))
            .padding(.horizontal, 10)
            .padding(.vertical, 4)
            .background(isOn ? Color.accentColor : Color(nsColor: .controlBackgroundColor), in: Capsule())
            .foregroundStyle(isOn ? Color.white : Color.secondary)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(AccessibilityID.logsRegex)
        .accessibilityAddTraits(isOn ? [.isSelected] : [])
        .help("Interpret the search as a PCRE2 regular expression")
        .accessibilityValue(isOn ? "On" : "Off")
    }

    /// Variant 5: the filter menu (≡) holding Regex and Follow toggles.
    private var filterMenu: some View {
        @Bindable var preferences = preferences

        return Menu {
            Toggle("Regex", isOn: regexBinding)
            Toggle("Follow", isOn: $preferences.followsLog)
            Divider()
            Button("Refresh") { model.reloadToken += 1 }
        } label: {
            Image(systemName: "line.3.horizontal")
                .font(.caption.weight(.semibold))
                .frame(width: 26, height: 26)
                .background(.quaternary, in: Circle())
        }
        .menuIndicator(.hidden)
        .accessibilityIdentifier(AccessibilityID.logsFilterMenu)
        .help("Filters")
        .accessibilityLabel(Text("Filters"))
    }

    /// Console-style detail panel for the clicked log entry (variant-independent).
    private func detailPanel(_ entry: LauncherLogEntry) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                Text(entry.target)
                    .font(.headline)
                    .lineLimit(1)
                Spacer()
                Text(entry.timestamp.formatted(.iso8601.time(includingFractionalSeconds: true).timeSeparator(.colon)))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                Button {
                    selectedEntry = nil
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help("Close details")
                .accessibilityLabel(Text("Close details"))
            }
            HStack(spacing: 14) {
                LabeledContent("Source", value: entry.source.rawValue)
                LabeledContent("Level", value: entry.level.rawValue.uppercased())
                Spacer()
            }
            .font(.caption)
            Text(entry.message)
                .font(.body)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(12)
        .background(.bar)
    }

    /// The regex checkbox binding (see ``LogsModel/regexEnabled``).
    private var regexBinding: Binding<Bool> {
        Binding(
            get: { model.regexEnabled },
            set: { newValue in
                if model.regexEnabled != newValue { model.regexEnabled = newValue }
            }
        )
    }

    /// A selection binding for one `LogQuery` field that ignores
    /// no-change assignments, so AppKit KVO write-backs cannot retrigger
    /// observation (see `RootView.routeSelection`).
    private func guardedBinding<Value: Equatable>(
        _ keyPath: WritableKeyPath<LogQuery, Value>
    ) -> Binding<Value> {
        Binding(
            get: { model.query[keyPath: keyPath] },
            set: { newValue in
                if model.query[keyPath: keyPath] != newValue {
                    model.query[keyPath: keyPath] = newValue
                }
            }
        )
    }

    /// Whether the viewer should scroll to the newest line.
    private var followsNewest: Bool {
        preferences.followsLog && model.query.order == .time && model.query.pattern.isEmpty
    }

    /// Core-unavailable banner: local logs keep showing underneath;
    /// Retry re-asks the core, Protocol jumps to the gRPC trace filter.
    private func coreUnavailableBanner(_ message: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "wifi.slash")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            Text(message)
                .font(.callout)
                .lineLimit(2)
            Spacer()
            Button("Retry") { model.reloadToken += 1 }
                .buttonStyle(.bordered).controlSize(.small)
                .accessibilityIdentifier(AccessibilityID.logsRetry)
            if preferences.developerMode {
                Button("Protocol") { model.query.source = .protocol }
                    .buttonStyle(.bordered).controlSize(.small)
                    .accessibilityIdentifier(AccessibilityID.logsProtocolFilter)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
    }

    @ViewBuilder
    private var content: some View {
        if model.isLoading {
            ProgressView("Reading logs…")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let loadError = model.loadError, model.entries.isEmpty {
            ContentUnavailableView("Logs Unavailable", systemImage: "text.alignleft", description: Text(loadError))
        } else if !model.hasCurrentOutput {
            ProgressView("Filtering…")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if model.output.count == 0 && model.searchError == nil {
            ContentUnavailableView(
                "No Lines",
                systemImage: "magnifyingglass",
                description: Text("Change the search or the filters.")
            )
        } else {
            LogTextView(
                entries: model.output.entries,
                query: model.completedQuery ?? model.query,
                follow: followsNewest,
                onSelectLine: { index in
                    if model.output.entries.indices.contains(index) {
                        selectedEntry = model.output.entries[index]
                    }
                }
            )
        }
    }

    private var controls: some View {
        @Bindable var model = model
        @Bindable var preferences = preferences

        return HStack(spacing: 10) {
            if app.regexVariant == 5 {
                filterMenu
            }
            Picker("Source", selection: guardedBinding(\.source)) {
                Text("Game").tag(LauncherLogSource?.some(.game))
                Text("Core").tag(LauncherLogSource?.some(.core))
                Text("Launcher").tag(LauncherLogSource?.some(.launcher))
                if preferences.developerMode {
                    Text("Protocol").tag(LauncherLogSource?.some(.protocol))
                }
                Text("All").tag(LauncherLogSource?.none)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .accessibilityIdentifier(AccessibilityID.logsSourceFilter)

            Picker("Level", selection: guardedBinding(\.level)) {
                Text("All Levels").tag(LauncherLogLevel?.none)
                ForEach(LauncherLogLevel.allCases, id: \.self) { level in
                    Text(level == .unknown ? String(localized: "No Level") : level.rawValue.uppercased())
                        .tag(Optional(level))
                }
            }
            .labelsHidden()
            .accessibilityIdentifier(AccessibilityID.logsLevelFilter)

            Picker("Order", selection: guardedBinding(\.order)) {
                Text("By Time").tag(LogQuery.Order.time)
                Text("By Level").tag(LogQuery.Order.level)
            }
            .labelsHidden()
            .accessibilityIdentifier(AccessibilityID.logsSortOrder)

            if app.regexVariant == 3 {
                regexChip
            }

            Toggle("Follow", isOn: $preferences.followsLog)
                .toggleStyle(.checkbox)
                .accessibilityIdentifier(AccessibilityID.logsFollow)
                .disabled(model.query.order != .time || !model.query.pattern.isEmpty)
                .help("Scroll to the end when the log updates without a search")

            Spacer()

            if model.hasCurrentOutput && !model.isLoading && model.loadError == nil && model.searchError == nil {
                Text(verbatim: model.output.count.formatted())
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(Text("Lines: \(model.output.count)"))
            }

            Button("Refresh", systemImage: "arrow.clockwise") { model.reloadToken += 1 }
                .accessibilityIdentifier(AccessibilityID.logsRefresh)
                .labelStyle(.iconOnly)
                .help("Reload the log snapshot")
                .disabled(model.isLoading)

            Button("Copy", systemImage: "doc.on.doc") { MacIntegration.copy(model.output.text) }
                .accessibilityIdentifier(AccessibilityID.logsCopy)
                .labelStyle(.iconOnly)
                .help("Copy the filtered lines")
                .disabled(!model.hasCurrentOutput || model.isLoading || model.loadError != nil
                    || model.output.count == 0 || model.searchError != nil)
            // No "Show in Finder": the core does not report a log path
            // yet (Settings ▸ Logs explains), so no dead control here.
        }
        .controlSize(.small)
        .padding(10)
    }
}
