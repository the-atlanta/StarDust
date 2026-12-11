import Foundation

/// A steady "time left" for downloads: nothing until the speed has been
/// observed for a few seconds, then a heavily damped value.
struct ProgressEstimate: Equatable {
    /// How long samples must accumulate before an estimate is shown.
    static let settleSeconds: Double = 5

    private var firstSample: Date?
    private var smoothed: Double?
    private var lastSample: Date?

    mutating func add(etaSecs: Int64?, at now: Date = Date()) {
        guard let etaSecs, etaSecs > 0 else {
            self = ProgressEstimate()
            return
        }
        if firstSample == nil { firstSample = now }
        // The previous value ages while no new one arrives.
        let aged = smoothed.map { $0 - now.timeIntervalSince(lastSample ?? now) }
        smoothed = aged.map { max($0, 0) * 0.85 + Double(etaSecs) * 0.15 } ?? Double(etaSecs)
        lastSample = now
    }

    /// Rounded seconds left, or nil while the estimate is still settling.
    func seconds(at now: Date = Date()) -> Int? {
        guard let firstSample, let smoothed,
            now.timeIntervalSince(firstSample) >= Self.settleSeconds
        else { return nil }
        let value = Int(smoothed.rounded())
        return value < 60 ? max((value + 4) / 5 * 5, 5) : (value + 30) / 60 * 60
    }
}
