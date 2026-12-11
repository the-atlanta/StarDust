import Foundation

/// Returns `value` localized for the StardustClient resource bundle.
///
/// StardustClient ships its own String Catalog so that backend error
/// messages are localized together with the interface that presents them.
func stardustLocalized(_ value: String.LocalizationValue) -> String {
    String(localized: value, bundle: .stardustClient)
}

extension Bundle {
    /// The bundle that contains StardustClient's localizable resources.
    ///
    /// SwiftPM exposes resources through `Bundle.module`; an Xcode framework
    /// keeps them in the framework bundle next to the code.
    static let stardustClient: Bundle = {
        #if SWIFT_PACKAGE
        .module
        #else
        Bundle(for: BundleToken.self)
        #endif
    }()
}

private final class BundleToken {}
