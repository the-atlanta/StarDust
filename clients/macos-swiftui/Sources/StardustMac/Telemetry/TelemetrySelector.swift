import Foundation

/// Configured backend mode (`STARDUST_TELEMETRY_BACKEND`); also used for
/// the currently active backend, where `.off` means no reporter (the
/// Rust `ActiveBackend::Noop`). Mirrors `crates/telemetry` `BackendKind`.
enum TelemetryBackend: String, CaseIterable, Sendable, Hashable {
    case auto
    case hyperdx
    case rustrak
    case off

    /// Canonical lowercase name.
    var asString: String { rawValue }

    /// Name used in backend-switch log lines (Rust active-backend names:
    /// `off` is reported as `noop`).
    var activeName: String {
        switch self {
        case .auto: "auto"
        case .hyperdx: "hyperdx"
        case .rustrak: "rustrak"
        case .off: "noop"
        }
    }

    /// Parse from a lowercase name; case-insensitive, whitespace ignored.
    static func parse(_ input: String) -> TelemetryBackend? {
        let normalized = input.trimmingCharacters(in: .whitespaces).lowercased()
        return allCases.first { $0.rawValue == normalized }
    }
}

/// Rust `ActiveBackend`, naming alias kept for parity with the Rust crate.
typealias ActiveBackend = TelemetryBackend

/// Minimum log level to forward (`STARDUST_TELEMETRY_LEVEL`).
/// Ordered least to most severe, mirroring Rust `LogLevel`.
enum TelemetryLogLevel: Int, CaseIterable, Sendable, Hashable, Comparable {
    case trace
    case debug
    case info
    case warn
    case error

    /// Canonical lowercase name (`warn`, not `warning`).
    var asString: String {
        switch self {
        case .trace: "trace"
        case .debug: "debug"
        case .info: "info"
        case .warn: "warn"
        case .error: "error"
        }
    }

    static func < (lhs: TelemetryLogLevel, rhs: TelemetryLogLevel) -> Bool {
        lhs.rawValue < rhs.rawValue
    }

    /// Parse from a lowercase name; `warn` and `warning` both mean `.warn`.
    static func parse(_ input: String) -> TelemetryLogLevel? {
        switch input.trimmingCharacters(in: .whitespaces).lowercased() {
        case "trace": .trace
        case "debug": .debug
        case "info": .info
        case "warn", "warning": .warn
        case "error": .error
        default: nil
        }
    }
}

/// Picks the backend to use next from the configured mode and probe
/// results. Mirror of Rust `next_backend` in `crates/telemetry/src/select.rs`:
/// `current` is accepted for call-site symmetry and future hysteresis; the
/// current rules ignore it (explicit modes always win, auto prefers HyperDX).
enum TelemetrySelector {
    static func nextBackend(
        mode: TelemetryBackend,
        current: TelemetryBackend,
        hyperdxAlive: Bool,
        rustrakAlive: Bool
    ) -> TelemetryBackend {
        switch mode {
        case .off:
            .off
        case .hyperdx:
            .hyperdx
        case .rustrak:
            .rustrak
        case .auto:
            if hyperdxAlive {
                .hyperdx
            } else if rustrakAlive {
                .rustrak
            } else {
                .off
            }
        }
    }
}
