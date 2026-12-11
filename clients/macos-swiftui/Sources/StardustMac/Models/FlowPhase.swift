/// Where the user is in the launch flow.
///
/// Transitions are driven by `AppState` methods, not by scattered booleans:
/// the app shows the loading screen while connecting, then Welcome on the
/// very first launch, then the mandatory sign-in screen, then the main UI.
enum FlowPhase {
    /// Connecting to the core (logo, spinner, app name).
    case loading
    /// First-launch welcome (shown once; persisted by the app scene).
    case welcome
    /// Sign-in gate before the main interface.
    case login
    /// The main launcher interface.
    case main
}
