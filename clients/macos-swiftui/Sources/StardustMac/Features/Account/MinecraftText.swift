import AppKit
import StardustClient
import SwiftUI

/// Text drawn by the core in the game's own font, so the nickname and badge
/// glyphs look as in chat. Plain monospaced text until (or unless) the core
/// has the client's font.
struct MinecraftText: View {
    @Environment(AppState.self) private var app
    let runs: [GameTextRun]
    /// Points per font pixel.
    var size: CGFloat = 2
    @State private var image: NSImage?

    private var plain: String { runs.map(\.text).joined() }

    var body: some View {
        Group {
            if let image {
                Image(nsImage: image)
                    .interpolation(.none)
                    .resizable()
                    .frame(width: image.size.width, height: image.size.height)
            } else {
                Text(verbatim: plain).font(.system(size: size * 8, design: .monospaced))
            }
        }
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: plain))
        .task(id: runs) { await draw() }
    }

    private func draw() async {
        // Two screen pixels per point, an even number per font pixel.
        let scale = max(2, Int(size) * 2)
        guard let png = try? await app.backend.renderText(runs, scale: scale),
              let rep = NSBitmapImageRep(data: png)
        else {
            image = nil
            return
        }
        let points = NSSize(
            width: CGFloat(rep.pixelsWide) * size / CGFloat(scale),
            height: CGFloat(rep.pixelsHigh) * size / CGFloat(scale))
        let result = NSImage(size: points)
        result.addRepresentation(rep)
        image = result
    }
}
