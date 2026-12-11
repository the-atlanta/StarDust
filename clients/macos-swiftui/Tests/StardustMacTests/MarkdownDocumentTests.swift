import AppKit
import StardustClient
import SwiftUI
import XCTest

@testable import StardustMac

@MainActor
final class MarkdownDocumentTests: XCTestCase {
    func testDemoPostUsesEveryBlockKind() throws {
        let blocks = MarkdownDocument.blocks(SampleData.demoPost)
        var levels: Set<Int> = []
        var kinds: Set<String> = []
        var checks: [Bool] = []
        var depth = 0
        func walk(_ blocks: [MarkdownBlock], _ level: Int) {
            for block in blocks {
                switch block {
                case .heading(let value, _): levels.insert(value)
                case .paragraph: kinds.insert("paragraph")
                case .image(let url, _):
                    kinds.insert("image")
                    XCTAssertEqual(url.scheme, "asset")
                case .code(let language, let text):
                    kinds.insert("code")
                    XCTAssertEqual(language, "java")
                    XCTAssertTrue(text.contains("\n    System"))
                case .quote(let inner):
                    kinds.insert("quote")
                    depth = max(depth, level + 1)
                    walk(inner, level + 1)
                case .list(let ordered, let items):
                    kinds.insert(ordered ? "ordered" : "unordered")
                    checks += items.compactMap(\.checked)
                    items.forEach { walk($0.blocks, level) }
                case .table(let rows, let alignments):
                    kinds.insert("table")
                    XCTAssertEqual(rows.count, 3)
                    XCTAssertEqual(alignments, [.leading, .center, .trailing])
                case .rule: kinds.insert("rule")
                }
            }
        }
        walk(blocks, 0)
        XCTAssertEqual(levels, [1, 2, 3, 4, 5, 6])
        XCTAssertEqual(kinds, ["paragraph", "image", "code", "quote", "ordered", "unordered", "table", "rule"])
        XCTAssertEqual(checks, [true, false])
        XCTAssertEqual(depth, 2)

        // Optional picture of the rendering for a human to look at.
        if let path = ProcessInfo.processInfo.environment["STARDUST_MARKDOWN_PNG"] {
            let view = MarkdownView(blocks: blocks).padding(24).frame(width: 640)
                .background(Color(white: 0.12)).environment(\.colorScheme, .dark)
                .environment(AppState(backend: MockLauncherBackend(), isMock: true))
            let renderer = ImageRenderer(content: view)
            let image = try XCTUnwrap(renderer.cgImage)
            try XCTUnwrap(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]))
                .write(to: URL(fileURLWithPath: path))
        }
    }
}
