import AVFoundation
import ScreenCaptureKit

/// Records one app's window at a time (other apps never enter the frame) from
/// screenshots on a timer: the system stopped SCStreams mid-recording (-3821).
/// The source can be switched while recording; the canvas size stays fixed.
final class Capture: @unchecked Sendable {
    /// What to shoot, and a check that it is still safe to show.
    struct Shot {
        let filter: SCContentFilter
        let config: SCStreamConfiguration
        let allowed: @Sendable () -> Bool
    }

    private var writer: AVAssetWriter?
    private var loop: Task<Void, any Error>?
    private var canvas = CGSize.zero
    private let lock = NSLock()
    private var current: Shot?

    private var shot: Shot? { lock.withLock { current } }

    /// Stops adding frames (the last one is held) while windows move.
    func hide() { lock.withLock { current = nil } }

    /// Switches to `pid`'s largest window, cropped by `crop`.
    func show(
        pid: pid_t, crop: @Sendable (CGRect) -> CGRect,
        allowed: @escaping @Sendable () -> Bool = { true }
    ) async throws {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let app = content.applications.first(where: { $0.processID == pid }),
              let window = content.windows
                  .filter({ $0.owningApplication?.processID == pid && $0.windowLayer == 0 })
                  .max(by: { $0.frame.width < $1.frame.width }),
              window.frame.width > 600,
              let display = content.displays.first(where: { $0.frame.intersects(window.frame) })
        else { throw Failure("window of pid \(pid) is not fully on screen") }
        let frame = crop(window.frame).intersection(display.frame)
        if canvas == .zero { canvas = CGSize(width: frame.width * 2, height: frame.height * 2) }
        let config = SCStreamConfiguration()
        config.sourceRect = frame.offsetBy(dx: -display.frame.minX, dy: -display.frame.minY)
        config.width = Int(canvas.width)
        config.height = Int(canvas.height)
        config.showsCursor = false
        let filter = SCContentFilter(display: display, including: [app], exceptingWindows: [])
        lock.withLock { current = Shot(filter: filter, config: config, allowed: allowed) }
    }

    /// Starts writing the source chosen by the last `show`.
    func start(to url: URL) throws {
        try? FileManager.default.removeItem(at: url)
        let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.hevc,
            AVVideoWidthKey: Int(canvas.width), AVVideoHeightKey: Int(canvas.height),
        ])
        input.expectsMediaDataInRealTime = true
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: nil)
        writer.add(input)
        guard writer.startWriting() else { throw writer.error ?? Failure("cannot write video") }
        writer.startSession(atSourceTime: .zero)
        self.writer = writer

        nonisolated(unsafe) let (sink, target) = (adaptor, input)
        loop = Task.detached { [self] in
            let started = ContinuousClock.now
            var last = CMTime.invalid
            while !Task.isCancelled {
                if let shot, shot.allowed() {
                    let sample = try await SCScreenshotManager.captureSampleBuffer(
                        contentFilter: shot.filter, configuration: shot.config)
                    let elapsed = (ContinuousClock.now - started).components
                    let time = CMTime(
                        value: elapsed.seconds * 600 + elapsed.attoseconds / (1_000_000_000_000_000_000 / 600),
                        timescale: 600)
                    // Checked again: the source may have changed mid-shot.
                    if shot.allowed(), let pixels = sample.imageBuffer, target.isReadyForMoreMediaData,
                       !last.isValid || time > last {
                        sink.append(pixels, withPresentationTime: time)
                        last = time
                    }
                }
                try await Task.sleep(for: .milliseconds(40))
            }
        }
    }

    func stop() async throws {
        loop?.cancel()
        // A cancelled sleep is expected; anything else is a lost recording.
        do { try await loop?.value } catch is CancellationError {}
        guard let writer else { return }
        for input in writer.inputs { input.markAsFinished() }
        await writer.finishWriting()
        self.writer = nil
        canvas = .zero
        if writer.status != .completed { throw writer.error ?? Failure("video not finalized") }
    }
}
