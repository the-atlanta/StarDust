import AppKit

/// Procedural 64×64 Minecraft skin textures for mock players.
///
/// The live core does not provide skins yet, so demo players get a
/// deterministic generated texture (same name → same skin) and live
/// players fall back to an initial placeholder in `HeadView`.
enum SkinTextures {
    private static let skinTones: [NSColor] = [
        NSColor(srgbRed: 0.98, green: 0.80, blue: 0.66, alpha: 1),
        NSColor(srgbRed: 0.92, green: 0.70, blue: 0.52, alpha: 1),
        NSColor(srgbRed: 0.80, green: 0.57, blue: 0.40, alpha: 1),
        NSColor(srgbRed: 0.62, green: 0.42, blue: 0.29, alpha: 1),
        NSColor(srgbRed: 0.45, green: 0.30, blue: 0.21, alpha: 1),
        NSColor(srgbRed: 0.99, green: 0.87, blue: 0.74, alpha: 1),
    ]
    private static let hairColors: [NSColor] = [
        NSColor(srgbRed: 0.35, green: 0.22, blue: 0.10, alpha: 1),
        NSColor(srgbRed: 0.10, green: 0.08, blue: 0.06, alpha: 1),
        NSColor(srgbRed: 0.75, green: 0.55, blue: 0.25, alpha: 1),
        NSColor(srgbRed: 0.55, green: 0.15, blue: 0.10, alpha: 1),
        NSColor(srgbRed: 0.85, green: 0.72, blue: 0.45, alpha: 1),
        NSColor(srgbRed: 0.30, green: 0.30, blue: 0.33, alpha: 1),
    ]
    private static let irisColors: [NSColor] = [
        NSColor(srgbRed: 0.20, green: 0.35, blue: 0.65, alpha: 1),
        NSColor(srgbRed: 0.30, green: 0.55, blue: 0.25, alpha: 1),
        NSColor(srgbRed: 0.45, green: 0.30, blue: 0.15, alpha: 1),
        NSColor(srgbRed: 0.35, green: 0.20, blue: 0.45, alpha: 1),
    ]
    private static let capColors: [NSColor] = [
        NSColor(srgbRed: 0.75, green: 0.20, blue: 0.20, alpha: 1),
        NSColor(srgbRed: 0.20, green: 0.40, blue: 0.75, alpha: 1),
        NSColor(srgbRed: 0.25, green: 0.60, blue: 0.35, alpha: 1),
        NSColor(srgbRed: 0.90, green: 0.65, blue: 0.20, alpha: 1),
    ]

    /// A stable seed for a player name (stable within one process run).
    static func seed(forName name: String) -> Int {
        abs(name.hashValue) % 997
    }

    /// Builds a deterministic 64×64 skin texture for `seed`.
    ///
    /// Layout rectangles use skin-file coordinates (top-left origin);
    /// `NSImage.lockFocus` drawing is bottom-left origin, so `fill`
    /// converts `y` (from the top) to `64 - y - h` (from the bottom).
    static func mockSkin(seed: Int) -> NSImage {
        let tone = skinTones[seed % skinTones.count]
        let hair = hairColors[(seed / 6) % hairColors.count]
        let iris = irisColors[(seed / 36) % irisColors.count]
        let cap = capColors[(seed / 144) % capColors.count]
        let shirt = hairColors[(seed / 3 + 2) % hairColors.count]

        let size = 64
        let image = NSImage(size: NSSize(width: size, height: size))
        image.lockFocus()

        func fill(_ color: NSColor, _ x: Int, _ yTop: Int, _ w: Int, _ h: Int) {
            color.setFill()
            NSRect(x: x, y: size - yTop - h, width: w, height: h).fill()
        }

        // Whole canvas: skin tone, then a shirt torso below the head band.
        fill(tone, 0, 0, size, size)
        fill(shirt, 16, 20, 24, 16)
        // Hair on the front face: top rows and side strands.
        fill(hair, 8, 8, 8, 2)
        fill(hair, 8, 10, 1, 4)
        fill(hair, 15, 10, 1, 4)
        // Eyes: white + iris on both sides.
        let white = NSColor.white
        fill(white, 9, 12, 1, 1); fill(iris, 10, 12, 1, 1)
        fill(iris, 13, 12, 1, 1); fill(white, 14, 12, 1, 1)
        // Nose and mouth in a darker tone.
        let dark = tone.blended(withFraction: 0.25, of: .black) ?? tone
        fill(dark, 11, 14, 2, 1)
        fill(dark, 10, 15, 4, 1)
        // Hat layer is transparent except where the cap is drawn: clear the
        // hat region (bottom-left coords) before painting the cap over it.
        NSGraphicsContext.current?.cgContext.clear(CGRect(x: 40, y: 48, width: 8, height: 8))
        // Hat layer: a cap over the top rows (seed decides the color).
        if seed % 2 == 0 {
            fill(cap, 40, 8, 8, 3)
            fill(cap, 40, 11, 8, 1)
        }

        image.unlockFocus()
        return image
    }

    /// The cape color for a mock skin (procedural, same seed → same cape).
    static func mockCapeColor(seed: Int) -> NSColor {
        capColors[(seed / 99 + 1) % capColors.count]
    }

    /// The head portrait: the hat layer over the face on the same 8×8 grid,
    /// so small icons keep square pixels.
    static func headImage(from skin: NSImage) -> NSImage {
        guard let source = skin.cgImage(forProposedRect: nil, context: nil, hints: nil)
        else { return NSImage() }
        let parts = headParts(x: 0, top: 0).map { part in
            Part(u: part.u, v: part.v, width: 8, height: 8, x: 0, top: 0,
                 inflate: 0, isOverlay: part.isOverlay)
        }
        return render(source, parts: parts, width: 8, height: 8, margin: 0)
    }
}
