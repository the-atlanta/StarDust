import AppKit
import XCTest

@testable import StardustMac

/// Tests for the procedural mock skins and head rendering.
final class HeadViewTests: XCTestCase {
    private func pixels(_ image: NSImage) -> [UInt8] {
        let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil)!
        let data = cg.dataProvider!.data! as Data
        let bytes = [UInt8](data)
        // Normalize to one RGBA quad per pixel, honoring bytesPerRow padding.
        var out: [UInt8] = []
        out.reserveCapacity(cg.width * cg.height * 4)
        for y in 0..<cg.height {
            let row = y * cg.bytesPerRow
            out.append(contentsOf: bytes[row..<(row + cg.width * 4)])
        }
        return out
    }

    func testMockSkinIs64x64AndDeterministic() {
        let a = SkinTextures.mockSkin(seed: 7)
        let b = SkinTextures.mockSkin(seed: 7)
        XCTAssertEqual(a.size, NSSize(width: 64, height: 64))
        XCTAssertEqual(pixels(a), pixels(b))
    }

    func testDifferentSeedsProduceDifferentSkins() {
        XCTAssertNotEqual(pixels(SkinTextures.mockSkin(seed: 7)), pixels(SkinTextures.mockSkin(seed: 8)))
    }

    func testHeadImageHasFaceUnderHat() {
        let head = SkinTextures.headImage(from: SkinTextures.mockSkin(seed: 10))
        XCTAssertEqual(head.size, NSSize(width: 8, height: 8))
        let px = pixels(head)
        // The face is fully opaque; only the hat's overhang may be clear.
        var opaque = 0
        for i in stride(from: 3, to: px.count, by: 4) where px[i] > 0 { opaque += 1 }
        XCTAssertGreaterThanOrEqual(opaque, 64 * 64)
        // At least four distinct colors (skin, hair, iris/white, cap/shirt tone).
        var colors = Set<UInt32>()
        for i in stride(from: 0, to: px.count, by: 4) {
            colors.insert(UInt32(px[i]) << 16 | UInt32(px[i + 1]) << 8 | UInt32(px[i + 2]))
        }
        XCTAssertGreaterThanOrEqual(colors.count, 4)
    }

    func testSeedForNameIsStableWithinRun() {
        XCTAssertEqual(SkinTextures.seed(forName: "Nikki"), SkinTextures.seed(forName: "Nikki"))
        XCTAssertNotEqual(SkinTextures.seed(forName: "Nikki"), SkinTextures.seed(forName: "Steve"))
    }
}

