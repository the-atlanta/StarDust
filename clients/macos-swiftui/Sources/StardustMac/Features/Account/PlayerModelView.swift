import AppKit
import StardustClient
import SwiftUI

/// The player model, drawn by the core (both skin layers and the cape).
/// Dragging turns it; frames are cached per angle.
struct PlayerModelView: View {
    @Environment(AppState.self) private var app
    var pose = "stand"
    var hideCape = false
    /// A skin to try on instead of the account's own.
    var skin: Data?
    var slim: Bool?
    var hasCape: Binding<Bool>?
    /// Offered when there is nothing to draw.
    var emptyAction: (() -> Void)?

    @State private var model = Turntable()
    @State private var dragStart: Double?

    /// Degrees turned per point dragged.
    private static let turnRate = 0.8

    private var request: PlayerRenderRequest {
        PlayerRenderRequest(pose: pose, hideCape: hideCape, skin: skin, slim: slim)
    }

    var body: some View {
        ZStack {
            if let image = model.image {
                Image(decorative: image, scale: 2).resizable().scaledToFit()
            } else if let failure = model.failure {
                VStack(spacing: 8) {
                    Image(systemName: "person.crop.rectangle")
                        .font(.largeTitle)
                        .foregroundStyle(.secondary)
                    Text(failure)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                    if let emptyAction {
                        Button("Wardrobe…", action: emptyAction)
                    }
                }
                .padding()
            } else {
                ProgressView().controlSize(.small)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { value in
                    model.stop()
                    let start = dragStart ?? model.yaw
                    dragStart = start
                    model.yaw = start - value.translation.width * Self.turnRate
                }
                .onEnded { value in
                    dragStart = nil
                    model.fling(-value.velocity.width * Self.turnRate)
                })
        .help("Drag to turn")
        .accessibilityLabel(Text("Player model"))
        .task(id: Key(request: request, revision: app.skinRevision)) { await draw() }
        .onChange(of: model.hasCape) { hasCape?.wrappedValue = model.hasCape }
        .onDisappear { model.stop() }
    }

    private struct Key: Equatable {
        let request: PlayerRenderRequest
        let revision: Int
    }

    private func draw() async {
        if app.isMock {
            let source = skin.flatMap { NSImage(data: $0) }
                ?? SkinTextures.mockSkin(seed: SkinTextures.seed(forName: app.account.username))
            model.show(SkinTextures.bodyImage(from: source, cape: nil, slim: slim ?? false))
        } else {
            await model.load(request, from: app.backend)
        }
    }
}
