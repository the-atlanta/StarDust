import Foundation

/// Which launcher design the core supervises. The core is the broker:
/// clients ask it to launch/switch variants, never spawn each other.
public enum LauncherVariantKind: String, Equatable, Sendable, CaseIterable {
    case macos
    case gpui

    /// Human-readable design name for Settings copy.
    public var title: String {
        switch self {
        case .macos: "new design (macOS)"
        case .gpui: "legacy design"
        }
    }
}

/// The core-tracked launcher process, as reported by `LauncherService`.
public struct LauncherDesignState: Equatable, Sendable {
    /// Whether a launcher process is currently tracked and alive.
    public let alive: Bool
    /// Tracked pid (0 when nothing is tracked).
    public let pid: Int64
    /// Tracked variant, when alive.
    public let variant: LauncherVariantKind?
    /// When the tracked launcher was started (epoch ms, 0 when none).
    public let startedAtMs: Int64
    /// Whether stopping the tracked launcher is currently safe
    /// (no active core operations, game not running).
    public let safeToStop: Bool

    public init(
        alive: Bool, pid: Int64 = 0, variant: LauncherVariantKind? = nil,
        startedAtMs: Int64 = 0, safeToStop: Bool = false
    ) {
        self.alive = alive
        self.pid = pid
        self.variant = variant
        self.startedAtMs = startedAtMs
        self.safeToStop = safeToStop
    }

    /// Nothing tracked.
    public static let none = LauncherDesignState(alive: false)
}

/// Outcome of a core-side design switch.
public struct LauncherSwitchOutcome: Equatable, Sendable {
    /// Pid of the now-running variant.
    public let pid: Int64
    /// The variant now running.
    public let variant: LauncherVariantKind
    /// Whether the previous launcher was stopped for the switch.
    public let killedPrevious: Bool

    public init(pid: Int64, variant: LauncherVariantKind, killedPrevious: Bool) {
        self.pid = pid
        self.variant = variant
        self.killedPrevious = killedPrevious
    }
}
