import StardustClient
import SwiftUI

/// The build screen on the real core: the same header, section picker and
/// lists as the demo screen, limited to what the player may change.
struct LiveBuildView: View {
    @Environment(AppState.self) private var app
    @State private var tab = ModChoice.Folder.mods
    @State private var search = ""
    @State private var content: [ModChoice] = []
    @State private var loading = true
    @State private var failure: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            header
            Picker("Section", selection: $tab) {
                ForEach(ModChoice.Folder.allCases, id: \.self) { folder in
                    Text(title(folder))
                        .tag(folder)
                        .accessibilityIdentifier(AccessibilityID.buildTab(folder.rawValue))
                }
            }
            .accessibilityIdentifier(AccessibilityID.buildSectionPicker)
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(maxWidth: 400)
            if let failure {
                Text(failure).font(.callout).foregroundStyle(.orange)
            }
            list
        }
        .padding()
        .searchable(text: $search, placement: .toolbar, prompt: Text("Search"))
        .task { await load() }
    }

    private var header: some View {
        HStack(spacing: 12) {
            Image(systemName: "shippingbox.fill")
                .font(.system(size: 40))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 6) {
                Text("Stardust \(app.launchBuild?.version ?? "")")
                    .font(.title2.bold())
                Text("Minecraft \(app.launchBuild?.minecraft ?? "") · \(app.launchBuild?.loader ?? "")")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            Spacer()
        }
    }

    private var list: some View {
        let rows = content.filter {
            $0.folder == tab && (search.isEmpty || $0.name.localizedCaseInsensitiveContains(search))
        }
        return List(rows) { item in
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.name).font(.callout.weight(.medium)).lineLimit(1)
                    if !item.version.isEmpty {
                        Text(item.version).font(.caption).foregroundStyle(.secondary)
                    }
                }
                Spacer()
                Toggle(item.name, isOn: Binding(
                    get: { item.enabled },
                    set: { value in Task { await set(item, enabled: value) } }
                ))
                .toggleStyle(.switch)
                .labelsHidden()
                .controlSize(.mini)
                .accessibilityIdentifier(AccessibilityID.buildModToggle(item.id))
            }
            .padding(.vertical, 2)
        }
        .listStyle(.inset)
        .frame(minHeight: 280)
        .overlay {
            if loading {
                ProgressView()
            } else if rows.isEmpty {
                ContentUnavailableView("Nothing optional here", systemImage: "shippingbox")
            }
        }
    }

    private func title(_ folder: ModChoice.Folder) -> String {
        switch folder {
        case .mods: String(localized: "Mods")
        case .shaderpacks: String(localized: "Shaders")
        case .resourcepacks: String(localized: "Resource Packs")
        }
    }

    private func load() async {
        do {
            content = try await app.backend.optionalContent()
            failure = nil
        } catch {
            failure = AppState.humanErrorText(error)
        }
        loading = false
    }

    private func set(_ item: ModChoice, enabled: Bool) async {
        do {
            try await app.backend.setContentEnabled(modID: item.modID, enabled: enabled)
            await load()
            app.liveMods = content.filter { $0.folder == .mods }
        } catch {
            failure = AppState.humanErrorText(error)
        }
    }
}
