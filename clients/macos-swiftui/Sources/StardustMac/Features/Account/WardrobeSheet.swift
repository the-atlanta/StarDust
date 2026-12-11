import AppKit
import StardustClient
import SwiftUI
import UniformTypeIdentifiers

/// Try a skin on the model, upload it, or copy one from a Mojang account.
/// The cape shown is the account's own; the server offers no cape choice.
struct WardrobeSheet: View {
    @Environment(AppState.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var store = AccountStore()

    @State private var pose = "stand"
    @State private var hideCape = false
    @State private var hasCape = false
    @State private var candidate: Data?
    @State private var slim = false
    @State private var source = ""
    @State private var keepSynced = false
    @State private var fileError: String?

    var body: some View {
        SheetChrome(title: String(localized: "Wardrobe"), subtitle: app.account.username) {
            HStack(alignment: .top, spacing: 20) {
                VStack(spacing: 10) {
                    PlayerModelView(
                        pose: pose, hideCape: hideCape, skin: candidate,
                        slim: candidate == nil ? nil : slim, hasCape: $hasCape)
                        .frame(width: 270, height: 360)
                    Picker("Pose", selection: $pose) {
                        Text("Standing").tag("stand")
                        Text("Arms crossed").tag("arms_crossed")
                        Text("Victory").tag("victory")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    if hasCape {
                        Toggle("Show cape", isOn: Binding(get: { !hideCape }, set: { hideCape = !$0 }))
                    }
                }
                .frame(width: 270)
                Form {
                    Section("Your PNG") {
                        Button("Choose PNG…") { choose() }
                            .accessibilityIdentifier(AccessibilityID.accountChoosePNG)
                        if let fileError {
                            Text(fileError).font(.caption).foregroundStyle(.red)
                        }
                        if candidate != nil {
                            Picker("Arms", selection: $slim) {
                                Text("Classic").tag(false)
                                Text("Slim").tag(true)
                            }
                            Button("Wear This Skin") { wear() }
                                .buttonStyle(.borderedProminent)
                            Text("The server changes the skin at your next join. Uploading removes an imported cape.")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Section("From a Mojang account") {
                        TextField("Name or UUID", text: $source)
                        Toggle("Keep in sync", isOn: $keepSynced)
                        Button("Import Skin and Cape") { importSkin() }
                            .disabled(source.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                }
                .formStyle(.grouped)
                .disabled(store.isBusy)
            }
            .padding(20)
        } footer: {
            Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
        }
        .frame(width: 660, height: 560)
    }

    private func choose() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let data = try? Data(contentsOf: url)
        guard let data, Self.isSkin(data) else {
            fileError = String(localized: "A skin is a 64×64 or 64×32 PNG up to 256 KB.")
            return
        }
        fileError = nil
        candidate = data
    }

    static func isSkin(_ data: Data) -> Bool {
        guard data.count <= 256 * 1024, let rep = NSBitmapImageRep(data: data) else { return false }
        return rep.pixelsWide == 64 && (rep.pixelsHigh == 64 || rep.pixelsHigh == 32)
    }

    private func wear() {
        guard let png = candidate else { return }
        change(success: String(localized: "Skin uploaded")) {
            try await app.backend.uploadSkin(png: png, slim: slim)
        }
    }

    private func importSkin() {
        let name = source.trimmingCharacters(in: .whitespaces)
        change(success: String(localized: "Skin imported")) {
            try await app.backend.importSkin(source: name, keepSynced: keepSynced)
        }
    }

    private func change(success: String, _ work: @escaping () async throws -> Void) {
        Task {
            if await store.perform(app, success: success, work) {
                candidate = nil
                app.skinRevision += 1
            }
        }
    }
}
