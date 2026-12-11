import AppKit
import XCTest

@testable import StardustMac

final class SkinBodyTests: XCTestCase {
    private func bitmap(_ image: NSImage) throws -> NSBitmapImageRep {
        NSBitmapImageRep(cgImage: try XCTUnwrap(image.cgImage(forProposedRect: nil, context: nil, hints: nil)))
    }

    /// A skin whose every pixel is green, under a red cape.
    func testCapeStaysBehindAndLimbsAreDrawn() throws {
        let context = try XCTUnwrap(CGContext(
            data: nil, width: 64, height: 64, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(red: 0, green: 1, blue: 0, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 64, height: 64))
        let skin = NSImage(cgImage: try XCTUnwrap(context.makeImage()), size: NSSize(width: 64, height: 64))
        let pixels = try bitmap(SkinTextures.bodyImage(from: skin, capeColor: .red))
        // Figure texel (x, y) with the one-texel margin, in output pixels.
        func green(_ x: Int, _ y: Int) -> Bool {
            (pixels.colorAt(x: (x + 1) * 8 + 4, y: (y + 1) * 8 + 4)?.greenComponent ?? 0) > 0.8
        }
        XCTAssertTrue(green(8, 4), "head")
        XCTAssertTrue(green(8, 12), "torso over the cape")
        XCTAssertTrue(green(6, 26), "leg over the cape")
        XCTAssertFalse(green(2, 29), "cape shows beside the legs")
    }

    /// Every opaque outer-layer texel of a real skin reaches the render:
    /// hat, jacket, both sleeves and both pant legs.
    func testEveryOuterLayerRegionIsDrawn() throws {
        let file = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().appendingPathComponent("../../../../memes/tsundere/skins/nikki.png")
        guard let skin = NSImage(contentsOf: file.standardized) else {
            throw XCTSkip("no local skin fixture")
        }
        let source = try bitmap(skin)
        let output = try bitmap(SkinTextures.bodyImage(from: skin, cape: nil))
        let overlays = SkinTextures.figureParts(slim: false, legacy: false).filter(\.isOverlay)
        XCTAssertEqual(overlays.count, 6)
        for part in overlays {
            let rect = part.rect(canvasHeight: 34 * 8, margin: 1)
            var checked = 0
            for dy in 0..<part.height {
                for dx in 0..<part.width {
                    let want = try XCTUnwrap(source.colorAt(x: part.u + dx, y: part.v + dy))
                    // Edge texels may sit under a neighbouring part's overhang.
                    guard want.alphaComponent > 0.99, dx > 0, dx < part.width - 1, dy > 0, dy < part.height - 1
                    else { continue }
                    let x = Int(rect.minX + (CGFloat(dx) + 0.5) * rect.width / CGFloat(part.width))
                    let top = 34 * 8 - rect.maxY
                    let y = Int(top + (CGFloat(dy) + 0.5) * rect.height / CGFloat(part.height))
                    let got = try XCTUnwrap(output.colorAt(x: x, y: y))
                    XCTAssertEqual(got.redComponent, want.redComponent, accuracy: 0.03, "u\(part.u) v\(part.v) \(dx),\(dy)")
                    XCTAssertEqual(got.greenComponent, want.greenComponent, accuracy: 0.03)
                    XCTAssertEqual(got.blueComponent, want.blueComponent, accuracy: 0.03)
                    checked += 1
                }
            }
            print("overlay u\(part.u) v\(part.v): \(checked) opaque texels verified")
        }
    }
}
