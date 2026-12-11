import Foundation

/// One progress event from a long-running core operation (sync/launch),
/// streamed while `install`/`launch` runs. `fraction` is the core's
/// 0…1 progress; `phase` is its machine stage string (`sync.downloading`,
/// `launch.checking_env`, …), shown to the user mapped to a label.
public struct OperationProgress: Equatable, Sendable {
    public var fraction: Double
    public var phase: String
    public var warnings: [String]
    /// Bytes downloaded so far, when the core reports them.
    public var downloadedBytes: Int64?
    /// Total bytes to download, when known.
    public var totalBytes: Int64?
    /// Estimated seconds remaining, when the core reports an ETA.
    public var etaSecs: Int64?
    /// Backend hint text for the current phase, when provided
    /// (e.g. "Подтвердите вход в Telegram" during passwordless auth).
    public var hint: String?

    public init(
        fraction: Double, phase: String, warnings: [String] = [],
        downloadedBytes: Int64? = nil, totalBytes: Int64? = nil, etaSecs: Int64? = nil,
        hint: String? = nil
    ) {
        self.fraction = fraction
        self.phase = phase
        self.warnings = warnings
        self.downloadedBytes = downloadedBytes
        self.totalBytes = totalBytes
        self.etaSecs = etaSecs
        self.hint = hint
    }
}
