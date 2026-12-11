import Foundation
import StardustClient

/// Design switch (Settings ▸ Interface): the core is the broker that
/// stops this launcher safely and detached-launches the other design.
/// The preference is persisted first, so it survives this app being
/// stopped mid-switch. When the core stops *this* app, the RPC reply
/// may never arrive — that is success-by-design, handled below.
extension AppState {

    /// Switches to the legacy (GPUI) design through the core.
    func switchToLegacyDesign(force: Bool = false) {
        switchDesign(to: .gpui, force: force)
    }

    /// Switches the launcher design through the core.
    ///
    /// - Parameters:
    ///   - variant: The design to launch.
    ///   - force: Stop the current launcher even when the core reports
    ///     it is not safe to stop (user-confirmed in the UI).
    func switchDesign(to variant: LauncherVariantKind, force: Bool = false) {
        guard !designSwitchBusy else { return }
        designSwitchBusy = true
        designSwitchNeedsForce = false
        settingsError = nil
        Task {
            defer { designSwitchBusy = false }
            let previous = coreSettings?.legacyDesign ?? (variant != .gpui)
            do {
                // Persist first: if the core stops this app during the
                // switch, the choice is already recorded in the core.
                if let updated = try? await backend.updateSettings(
                    .init(legacyDesign: variant == .gpui)) {
                    coreSettings = updated
                }
                let outcome = try await backend.switchLauncher(to: variant, force: force)
                ClientLogStore.shared.append(
                    source: .launcher, level: .info, target: "design",
                    message: "switch to \(outcome.variant.rawValue) ok (pid \(outcome.pid), killedPrevious=\(outcome.killedPrevious))")
                toast(
                    outcome.variant == .gpui
                        ? String(localized: "Switched to the legacy design")
                        : String(localized: "Switched to the new design"),
                    icon: "arrow.triangle.2.circlepath")
            } catch {
                let text = "\(error)"
                ClientLogStore.shared.append(
                    source: .launcher, level: .warn, target: "design",
                    message: "switch to \(variant.rawValue) failed: \(text)")
                if text.contains("launcher.unsafe_to_stop") {
                    // UI now offers the explicit force switch.
                    designSwitchNeedsForce = true
                    settingsError = Self.humanErrorText(error)
                } else if isUnavailableError(error) {
                    // The core likely stopped this very app on purpose;
                    // the new design is launching detached. Nothing to
                    // show in a dying window beyond the log line above.
                    ClientLogStore.shared.append(
                        source: .launcher, level: .info, target: "design",
                        message: "switch reply lost (connection closed) — expected when the core stops this launcher")
                } else {
                    settingsError = Self.humanErrorText(error)
                }
                // The switch did not happen: put the preference back. A
                // lost reply is not reverted, it may be our own stop.
                if !isUnavailableError(error),
                   let reverted = try? await backend.updateSettings(.init(legacyDesign: previous)) {
                    coreSettings = reverted
                }
            }
        }
    }

    private func isUnavailableError(_ error: Error) -> Bool {
        if let backendError = error as? LauncherBackendError,
           case .unavailable = backendError { return true }
        return false
    }

    /// Registers this process with the core (best effort) so a later
    /// design switch can stop exactly this launcher. Older cores
    /// without `LauncherService` simply refuse — ignored.
    func registerSelfWithCore() async {
        do {
            try await backend.registerLauncher(pid: getpid(), variant: .macos)
        } catch {
            ClientLogStore.shared.append(
                source: .launcher, level: .debug, target: "design",
                message: "self-register skipped: \(Self.humanErrorText(error))")
        }
    }
}
