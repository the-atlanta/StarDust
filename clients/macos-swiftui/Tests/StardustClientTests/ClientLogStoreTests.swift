import XCTest
@testable import StardustClient

/// Tests for the client-side log ring buffer (Launcher/Protocol sources).
final class ClientLogStoreTests: XCTestCase {
    func testAppendAndFilterBySource() {
        let store = ClientLogStore(capacity: 10)
        store.append(source: .launcher, level: .info, target: "app", message: "one")
        store.append(source: .protocol, level: .warn, target: "grpc", message: "two")
        store.append(source: .launcher, level: .error, target: "app", message: "three")

        XCTAssertEqual(store.entries().map(\.message), ["one", "two", "three"])
        XCTAssertEqual(store.entries(source: .launcher).map(\.message), ["one", "three"])
        XCTAssertEqual(store.entries(source: .protocol).map(\.message), ["two"])
        XCTAssertTrue(store.entries(source: .core).isEmpty)
    }

    func testRingDropsOldestBeyondCapacity() {
        let store = ClientLogStore(capacity: 3)
        for i in 0..<5 {
            store.append(source: .protocol, level: .debug, target: "grpc", message: "m\(i)")
        }
        XCTAssertEqual(store.entries().map(\.message), ["m2", "m3", "m4"])
    }

    func testRemoveAllClears() {
        let store = ClientLogStore(capacity: 10)
        store.append(source: .launcher, level: .info, target: "app", message: "x")
        store.removeAll()
        XCTAssertTrue(store.entries().isEmpty)
    }
}
