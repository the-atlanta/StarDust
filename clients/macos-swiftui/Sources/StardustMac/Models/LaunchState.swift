/// The lifecycle of an install, launch or stop operation.
///
/// The state machine is owned by ``AppState``:
/// `idle → downloading|launching → idle|running`, `running → preparing → idle`,
/// and any operation can end in ``failed(_:)``. Cancelling returns to the state
/// implied by the last build snapshot.
enum LaunchState: Equatable, Sendable {
    /// Nothing is happening.
    case idle
    /// A stop operation is in flight.
    case preparing
    /// Build files are being installed or downloaded.
    case downloading
    /// The game process is starting.
    case launching
    /// The game is running.
    case running
    /// The last operation failed with a human-readable reason.
    case failed(String)

    /// Whether an install, launch or stop operation is in flight.
    var isBusy: Bool {
        switch self {
        case .preparing, .downloading, .launching: true
        default: false
        }
    }

    /// Whether the game is running.
    var isRunning: Bool { self == .running }
}
