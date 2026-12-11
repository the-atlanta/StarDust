import XCTest

@testable import StardustMac

/// Tests for Markdown parsing of news bodies.
final class NewsMarkdownTests: XCTestCase {
    func testHeadingAndBoldAreParsed() {
        let parsed = NewsDetailView.attributedMarkdown("## What's new\n\nWe updated the **Performance** profile.")
        let plain = String(parsed.characters)
        XCTAssertTrue(plain.contains("What's new"))
        XCTAssertTrue(plain.contains("Performance"))
        XCTAssertFalse(plain.contains("**"))
    }

    func testGarbageFallsBackToPlainText() {
        let parsed = NewsDetailView.attributedMarkdown("(( not markdown at all [")
        XCTAssertEqual(String(parsed.characters), "(( not markdown at all [")
    }

    func testListItemsBecomePlainTextLines() {
        let parsed = NewsDetailView.attributedMarkdown("- one\n- two")
        let plain = String(parsed.characters)
        XCTAssertTrue(plain.contains("one"))
        XCTAssertTrue(plain.contains("two"))
    }
}

extension NewsMarkdownTests {
    func testNewsExcerptSkipsMarkdownHeadings() {
        XCTAssertEqual(
            NewsView.excerpt(of: "## What's new\n\nWe updated the **Performance** profiles."),
            "We updated the **Performance** profiles.")
        XCTAssertEqual(NewsView.excerpt(of: "Plain first line.\nSecond."), "Plain first line.")
        XCTAssertEqual(NewsView.excerpt(of: "# Only a heading"), "")
    }
}
