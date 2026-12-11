import Foundation

/// A recorded crash report.
struct CrashEntry: Identifiable, Equatable, Sendable {
    /// How serious the crash was.
    enum Severity: String, CaseIterable, Sendable {
        /// A cosmetic or recoverable failure.
        case low
        /// The game stopped but the cause is known.
        case medium
        /// Repeated or unexplained failure.
        case high

        /// The localized name shown in the interface.
        var title: String {
            switch self {
            case .low: String(localized: "Low")
            case .medium: String(localized: "Medium")
            case .high: String(localized: "High")
            }
        }
    }

    /// Whether the AI analysis of the crash finished.
    enum AnalysisStatus: String, Sendable {
        /// Analysis is queued or in progress.
        case pending
        /// Analysis finished and produced a suggestion.
        case done
        /// Analysis failed; only the raw cause is shown.
        case failed
    }

    let id = UUID()
    /// A preformatted date, such as `Today, 18:42`.
    var date: String
    /// One-line summary.
    var summary: String
    /// The technical cause.
    var cause: String
    /// What the player can do about it.
    var suggestion: String
    /// How serious the crash was.
    var severity: Severity
    /// The state of the AI analysis.
    var aiStatus: AnalysisStatus
}
