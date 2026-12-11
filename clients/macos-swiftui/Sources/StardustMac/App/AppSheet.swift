import Foundation

/// A modal sheet presented by the main window.
///
/// Only one sheet is shown at a time, so a single optional value drives all
/// presentations instead of one boolean per sheet.
enum AppSheet: String, Identifiable, CaseIterable, Hashable {
    /// The wardrobe: the player model and skin changes.
    case skin
    /// The launcher update sheet.
    case update
    /// The crash history sheet.
    case crashHistory
    /// The command palette.
    case commandPalette
    /// The install/launch progress.
    case progress

    var id: String { rawValue }
}
