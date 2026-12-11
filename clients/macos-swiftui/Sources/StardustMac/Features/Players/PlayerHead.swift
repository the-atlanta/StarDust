import AppKit
import SwiftUI

/// An online player's head. Demo players get a procedural skin; live ones
/// the avatar the core fetches from the site, with the initial meanwhile.
struct PlayerHead: View {
    @Environment(AppState.self) private var app
    let name: String
    var size: CGFloat = 22
    @State private var avatar: NSImage?

    var body: some View {
        Group {
            if let avatar {
                Image(nsImage: avatar)
                    .interpolation(.none)
                    .resizable()
                    .frame(width: size, height: size)
                    .clipShape(RoundedRectangle(cornerRadius: size * 0.1))
                    .accessibilityHidden(true)
            } else {
                HeadView(
                    skin: app.isMock ? SkinTextures.mockSkin(seed: SkinTextures.seed(forName: name)) : nil,
                    name: name, size: size)
            }
        }
        .task(id: name) {
            guard !app.isMock else { return }
            avatar = (try? await app.backend.playerAvatar(username: name)).flatMap(NSImage.init(data:))
        }
    }
}
