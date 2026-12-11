import AppKit
import SwiftUI

/// A Minecraft player head rendered from a skin texture.
///
/// With a skin the view shows the face (8×8) with the hat layer overlaid,
/// nearest-neighbor scaled. Without one (live mode has no skin source yet)
/// it shows the player's initial as an honest placeholder instead of a
/// fabricated face. Name text sits next to the head in every list, so the
/// head itself stays decorative for accessibility.
struct HeadView: View {
    /// The skin texture, or `nil` for the placeholder.
    let skin: NSImage?
    /// The player name (used for the placeholder initial).
    let name: String
    /// The rendered size in points.
    var size: CGFloat = 28

    var body: some View {
        Group {
            if let skin {
                Image(nsImage: SkinTextures.headImage(from: skin))
                    .interpolation(.none)
                    .resizable()
                    .clipShape(RoundedRectangle(cornerRadius: size * 0.1))
            } else {
                ZStack {
                    Circle().fill(.quaternary)
                    Text(String(name.prefix(1)).uppercased())
                        .font(.system(size: size * 0.45, weight: .semibold))
                        .foregroundStyle(.secondary)
                }
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
