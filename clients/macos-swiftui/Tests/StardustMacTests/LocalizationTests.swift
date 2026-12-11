import XCTest

@testable import StardustMac

/// Guards that the String Catalog is compiled into the shipped bundle.
///
/// These assertions need the built app/framework bundles, so they only run
/// under Xcode; SwiftPM links a static library and has no app bundle to
/// inspect (the catalog itself is checked by the Xcode build).
final class LocalizationTests: XCTestCase {
    func testRussianCatalogIsCompiledIntoTheApp() throws {
        #if SWIFT_PACKAGE
        throw XCTSkip("Requires the Xcode-built app bundle")
        #endif
        let ruPath = try XCTUnwrap(Bundle.main.path(forResource: "ru", ofType: "lproj"), "No ru.lproj in the app bundle")
        let ru = try XCTUnwrap(Bundle(path: ruPath))
        XCTAssertEqual(ru.localizedString(forKey: "Play", value: nil, table: nil), "Играть")
        XCTAssertEqual(ru.localizedString(forKey: "Home", value: nil, table: nil), "Главная")
        XCTAssertEqual(ru.localizedString(forKey: "Search logs", value: nil, table: nil), "Поиск по логам")
    }

    func testRussianClientErrorsAreCompiledIntoTheFramework() throws {
        #if SWIFT_PACKAGE
        throw XCTSkip("Requires the Xcode-built StardustClient.framework")
        #endif
        let client = try XCTUnwrap(Bundle(identifier: "com.stardust.client"), "StardustClient.framework is not loaded")
        let ruPath = try XCTUnwrap(client.path(forResource: "ru", ofType: "lproj"), "No ru.lproj in the framework")
        let ru = try XCTUnwrap(Bundle(path: ruPath))
        XCTAssertEqual(
            ru.localizedString(forKey: "The local Stardust core is unavailable.", value: nil, table: nil),
            "Не удалось подключиться к локальному ядру Stardust."
        )
    }
}
