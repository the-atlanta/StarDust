import Foundation

/// Mock design supervision: mirrors the core's switch rules in-process
/// (same-variant no-op, unsafe refusal without force) without touching
/// any real process — demo mode must never spawn or kill anything.
extension MockLauncherBackend {

    public func launcherState() -> LauncherDesignState { trackedDesign }

    public func registerLauncher(pid: Int32, variant: LauncherVariantKind) {
        trackedDesign = LauncherDesignState(
            alive: true, pid: Int64(pid), variant: variant, safeToStop: true)
    }

    public func switchLauncher(
        to variant: LauncherVariantKind, force: Bool
    ) async throws -> LauncherSwitchOutcome {
        if trackedDesign.alive, trackedDesign.variant == variant {
            return LauncherSwitchOutcome(
                pid: trackedDesign.pid, variant: variant, killedPrevious: false)
        }
        if trackedDesign.alive, !trackedDesign.safeToStop, !force {
            throw LauncherBackendError.core("launcher.unsafe_to_stop")
        }
        let killedPrevious = trackedDesign.alive
        nextDesignPid += 1
        trackedDesign = LauncherDesignState(
            alive: true, pid: nextDesignPid, variant: variant, safeToStop: true)
        return LauncherSwitchOutcome(
            pid: nextDesignPid, variant: variant, killedPrevious: killedPrevious)
    }
}
