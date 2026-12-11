import AppKit

/// The flat front view of a player, nearest-neighbor. The skin's outer layer
/// (hat, jacket, sleeves, pant legs) is drawn slightly larger than the part
/// under it, as in the game, so it reads as a second layer.
extension SkinTextures {

    /// Output pixels per skin texel.
    static let renderScale = 8

    /// One front face: its place in the skin file and on the figure
    /// (figure texels, top-left origin; the figure is 16×32).
    struct Part {
        let u, v, width, height, x, top: Int
        /// Extra size on every side, in texels (0 for the base layer).
        let inflate: CGFloat
        /// Whether this is a face of the outer layer.
        var isOverlay: Bool

        func rect(canvasHeight: Int, margin: CGFloat) -> CGRect {
            let scale = CGFloat(renderScale)
            return CGRect(
                x: (CGFloat(x) + margin - inflate) * scale,
                y: CGFloat(canvasHeight) - (CGFloat(top + height) + margin + inflate) * scale,
                width: (CGFloat(width) + 2 * inflate) * scale,
                height: (CGFloat(height) + 2 * inflate) * scale)
        }
    }

    /// Head and hat; `x`/`top` place the head on the figure.
    static func headParts(x: Int, top: Int) -> [Part] {
        [Part(u: 8, v: 8, width: 8, height: 8, x: x, top: top, inflate: 0, isOverlay: false),
         Part(u: 40, v: 8, width: 8, height: 8, x: x, top: top, inflate: 0.5, isOverlay: true)]
    }

    /// Every front face in drawing order. Pre-1.8 skins (64×32) have no left
    /// limbs and no outer layer apart from the hat.
    static func figureParts(slim: Bool, legacy: Bool) -> [Part] {
        let arm = slim ? 3 : 4
        func base(_ u: Int, _ v: Int, _ w: Int, x: Int, top: Int) -> Part {
            Part(u: u, v: v, width: w, height: 12, x: x, top: top, inflate: 0, isOverlay: false)
        }
        func over(_ u: Int, _ v: Int, _ w: Int, x: Int, top: Int) -> Part {
            Part(u: u, v: v, width: w, height: 12, x: x, top: top, inflate: 0.25, isOverlay: true)
        }
        var parts = [
            base(20, 20, 8, x: 4, top: 8),
            base(44, 20, arm, x: 4 - arm, top: 8),
            base(legacy ? 44 : 36, legacy ? 20 : 52, arm, x: 12, top: 8),
            base(4, 20, 4, x: 4, top: 20),
            base(legacy ? 4 : 20, legacy ? 20 : 52, 4, x: 8, top: 20),
        ]
        if !legacy {
            parts += [
                over(4, 36, 4, x: 4, top: 20),
                over(4, 52, 4, x: 8, top: 20),
                over(20, 36, 8, x: 4, top: 8),
                over(44, 36, arm, x: 4 - arm, top: 8),
                over(52, 52, arm, x: 12, top: 8),
            ]
        }
        // The head is in front of the jacket's raised collar.
        return parts + headParts(x: 4, top: 0)
    }

    static func bodyImage(from skin: NSImage, capeColor: NSColor, slim: Bool = false) -> NSImage {
        body(skin, slim: slim) { context, area in
            guard capeColor.alphaComponent > 0 else { return }
            context.setFillColor(capeColor.cgColor)
            context.fill(area)
        }
    }

    static func bodyImage(from skin: NSImage, cape: NSImage?, slim: Bool = false) -> NSImage {
        let texture = cape?.cgImage(forProposedRect: nil, context: nil, hints: nil)
        return body(skin, slim: slim) { context, area in
            // The cape's outer face in the 64×32 layout.
            guard let texture else { return }
            let scale = CGFloat(texture.width) / 64
            let face = CGRect(x: scale, y: scale, width: 10 * scale, height: 16 * scale)
            if let part = texture.cropping(to: face) { context.draw(part, in: area) }
        }
    }

    /// The figure with one texel of margin for the outer layer (18×34).
    private static func body(
        _ skin: NSImage, slim: Bool, behind: (CGContext, CGRect) -> Void
    ) -> NSImage {
        guard let source = skin.cgImage(forProposedRect: nil, context: nil, hints: nil)
        else { return NSImage() }
        let cape = Part(u: 0, v: 0, width: 12, height: 22, x: 2, top: 8, inflate: 0, isOverlay: false)
        return render(
            source, parts: figureParts(slim: slim, legacy: isLegacy(source)),
            width: 18, height: 34, margin: 1
        ) { behind($0, cape.rect(canvasHeight: 34 * renderScale, margin: 1)) }
    }

    static func isLegacy(_ skin: CGImage) -> Bool { skin.height * 2 == skin.width }

    /// Draws `parts` on a canvas measured in texels.
    static func render(
        _ source: CGImage, parts: [Part], width: Int, height: Int, margin: CGFloat,
        behind: (CGContext) -> Void = { _ in }
    ) -> NSImage {
        guard let context = CGContext(
            data: nil, width: width * renderScale, height: height * renderScale,
            bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return NSImage() }
        context.interpolationQuality = .none
        context.setShouldAntialias(false)
        behind(context)
        let scale = CGFloat(source.width) / 64
        for part in parts {
            let area = CGRect(
                x: CGFloat(part.u) * scale, y: CGFloat(part.v) * scale,
                width: CGFloat(part.width) * scale, height: CGFloat(part.height) * scale)
            guard let piece = source.cropping(to: area) else { continue }
            // Old 64×32 skins often fill the unused hat with a solid color.
            if part.isOverlay, isLegacy(source), isOpaque(piece) { continue }
            context.draw(piece, in: part.rect(canvasHeight: height * renderScale, margin: margin))
        }
        guard let image = context.makeImage() else { return NSImage() }
        return NSImage(cgImage: image, size: NSSize(width: width, height: height))
    }

    private static func isOpaque(_ image: CGImage) -> Bool {
        let bitmap = NSBitmapImageRep(cgImage: image)
        return (0..<image.height).allSatisfy { y in
            (0..<image.width).allSatisfy { (bitmap.colorAt(x: $0, y: y)?.alphaComponent ?? 0) > 0.99 }
        }
    }
}
