import SwiftUI

/// A post's picture, fetched by the core (the client has no internet of its own).
struct NewsPicture: View {
    @Environment(AppState.self) private var app
    let url: URL?
    @State private var image: NSImage?

    var body: some View {
        Group {
            if let image {
                Image(nsImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    // Never upscaled past its own size, nor taller than a screenful.
                    .frame(maxWidth: image.size.width, maxHeight: 320, alignment: .leading)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
            } else {
                RoundedRectangle(cornerRadius: 10)
                    .fill(.quaternary)
                    .frame(height: 160)
                    .accessibilityHidden(true)
            }
        }
        .task(id: url) {
            // Demo posts use pictures from the app's own assets.
            if let url, url.scheme == "asset" {
                image = NSImage(named: String(url.absoluteString.dropFirst("asset:".count)))
                return
            }
            guard let url, let data = try? await app.backend.newsImage(url: url.absoluteString) else { return }
            image = NSImage(data: data)
        }
    }
}
