import AppKit
import ImageIO
import Observation
import StardustClient

/// Baked frames of one model and the view angle on them. Turning only picks
/// a frame, so it follows the pointer without asking the core.
@Observable @MainActor
final class Turntable {
    static let frameCount = 96

    private(set) var frames: [CGImage?] = Array(repeating: nil, count: Turntable.frameCount)
    /// Degrees; grows without bounds so spinning never jumps.
    var yaw: Double = 25
    private(set) var failure: String?
    private(set) var hasCape = false
    @ObservationIgnored private var velocity = 0.0
    @ObservationIgnored private var isStale = false
    @ObservationIgnored private var spin: Task<Void, Never>?

    /// The loaded frame nearest to the current angle.
    var image: CGImage? { frames[Self.nearest(to: yaw, loaded: frames.map { $0 != nil })] }

    static func nearest(to yaw: Double, loaded: [Bool]) -> Int {
        let count = loaded.count
        let exact = yaw / 360 * Double(count)
        let wanted = ((Int(exact.rounded()) % count) + count) % count
        for distance in 0...count / 2 {
            for index in [(wanted + distance) % count, (wanted - distance + count) % count]
            where loaded[index] {
                return index
            }
        }
        return wanted
    }

    /// Bakes `request`, keeping the old model on screen until the first frame.
    func load(_ request: PlayerRenderRequest, from backend: any LauncherBackend) async {
        var request = request
        request.yaw = yaw.truncatingRemainder(dividingBy: 360)
        if request.yaw < 0 { request.yaw += 360 }
        isStale = true
        do {
            try await backend.renderTurntable(request, frames: Self.frameCount) { [weak self] frame in
                guard let image = Self.decode(frame.png) else { return }
                await self?.store(image, frame: frame)
            }
            failure = nil
        } catch {
            guard !Task.isCancelled else { return }
            frames = Array(repeating: nil, count: Self.frameCount)
            failure = AppState.humanErrorText(error)
        }
    }

    private func store(_ image: CGImage, frame: TurntableFrame) {
        guard !Task.isCancelled, frames.indices.contains(frame.index) else { return }
        // The previous model stays until the new one has a picture.
        if isStale { frames = Array(repeating: nil, count: Self.frameCount) }
        isStale = false
        frames[frame.index] = image
        hasCape = frame.hasCape
        failure = nil
    }

    /// Shows a still picture (demo mode has no core to bake).
    func show(_ image: NSImage) {
        let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil)
        frames = Array(repeating: cg, count: Self.frameCount)
    }

    /// Decodes now, not at first draw, so scrubbing never stalls.
    nonisolated static func decode(_ png: Data) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(png as CFData, nil) else { return nil }
        let options = [kCGImageSourceShouldCacheImmediately: true] as CFDictionary
        return CGImageSourceCreateImageAtIndex(source, 0, options)
    }

    // MARK: Inertia

    func stop() {
        spin?.cancel()
        spin = nil
    }

    /// Keeps turning at `degreesPerSecond`, slowing down.
    func fling(_ degreesPerSecond: Double) {
        stop()
        velocity = max(-720, min(720, degreesPerSecond))
        spin = Task { [weak self] in
            var last = ContinuousClock.now
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(8))
                let now = ContinuousClock.now
                let step = (now - last) / .seconds(1)
                last = now
                guard let self, abs(self.velocity) > 8 else { return }
                self.yaw += self.velocity * step
                self.velocity *= exp(-3 * step)
            }
        }
    }
}
