import AppKit
import SwiftUI

/// Keeps the main window inside the screen's visible frame.
///
/// The ideal window size (1000×700) exceeds small displays (1024×600
/// school laptops), which left the bottom of the window unreachable.
/// On first appearance the window is shrunk to the visible frame minus
/// an 8 pt margin and centered; the user can resize it freely afterwards.
struct WindowFitView: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        // The hosting view is not in a window yet during makeNSView, so
        // clamp on the next runloop turns (one retry covers slow first layout).
        DispatchQueue.main.async { Self.clamp(view: view, attemptsLeft: 2) }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}

    /// Shrinks and centers the window hosting `view` when it exceeds the
    /// visible frame; retries a few times until the window exists.
    private static func clamp(view: NSView, attemptsLeft: Int) {
        guard let window = view.window else {
            if attemptsLeft > 0 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) {
                    clamp(view: view, attemptsLeft: attemptsLeft - 1)
                }
            }
            return
        }
        guard let screen = window.screen ?? NSScreen.main else { return }
        let visible = screen.visibleFrame.insetBy(dx: 8, dy: 8)
        let fitted = clampedFrame(windowFrame: window.frame, visibleFrame: visible)
        if fitted != window.frame {
            window.setFrame(fitted, display: true)
        }
        if window.minSize.width > visible.width {
            window.minSize.width = visible.width
        }
        if window.minSize.height > visible.height {
            window.minSize.height = visible.height
        }
    }

    /// Returns `windowFrame` shrunk to fit `visibleFrame` and centered in it.
    ///
    /// Frames smaller than the visible area only get centered; the separate
    /// margin is already baked into `visibleFrame` by the caller.
    static func clampedFrame(windowFrame: CGRect, visibleFrame: CGRect) -> CGRect {
        let width = min(windowFrame.width, visibleFrame.width)
        let height = min(windowFrame.height, visibleFrame.height)
        return CGRect(
            x: visibleFrame.minX + (visibleFrame.width - width) / 2,
            y: visibleFrame.minY + (visibleFrame.height - height) / 2,
            width: width,
            height: height
        )
    }
}
