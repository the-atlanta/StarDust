import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// Design switch through the core (`LauncherService`): the client only
/// asks; the core stops the tracked launcher when safe (or forced) and
/// detached-launches the other variant. Paths never come from here —
/// the core spawns only its configured allowlisted variant binaries.
extension GRPCLauncherBackend {

    public func launcherState() async throws -> LauncherDesignState {
        try await withClient(rpc: "launcher.getState") { client, options in
            let dto = try await Stardust_Core_V1_LauncherService.Client(wrapping: client)
                .getLauncherState(request: .init(message: .init()), options: options)
            return Self.mapLauncherState(dto)
        }
    }

    public func switchLauncher(
        to variant: LauncherVariantKind, force: Bool
    ) async throws -> LauncherSwitchOutcome {
        // A longer deadline than the 3 s default: a safe switch waits
        // for the current launcher to exit (and the other to spawn).
        // When the core stops *this* app the reply may never arrive —
        // callers treat that as success-by-design, not an error.
        try await withClient(rpc: "launcher.switch", deadline: .seconds(.seconds(15))) { client, options in
            var message = Stardust_Core_V1_SwitchLauncherRequest()
            message.variant = Self.protoVariant(variant)
            message.force = force
            let dto = try await Stardust_Core_V1_LauncherService.Client(wrapping: client)
                .switchLauncher(request: .init(message: message), options: options)
            guard let kind = Self.modelVariant(dto.variant) else {
                throw LauncherBackendError.core("launcher.bad_variant")
            }
            return LauncherSwitchOutcome(
                pid: dto.pid, variant: kind, killedPrevious: dto.killedPrevious)
        }
    }

    public func registerLauncher(pid: Int32, variant: LauncherVariantKind) async throws {
        var message = Stardust_Core_V1_RegisterLauncherRequest()
        message.pid = Int64(pid)
        message.variant = Self.protoVariant(variant)
        _ = try await withClient(rpc: "launcher.register", logSuccess: false) { client, options in
            try await Stardust_Core_V1_LauncherService.Client(wrapping: client)
                .registerLauncher(request: .init(message: message), options: options)
        }
    }

    /// Converts a wire variant into the client model (nil = unspecified).
    ///
    /// Exposed to tests so the mapping is verified without a core.
    static func modelVariant(_ dto: Stardust_Core_V1_LauncherVariant) -> LauncherVariantKind? {
        switch dto {
        case .macos: .macos
        case .gpui: .gpui
        case .unspecified, .UNRECOGNIZED: nil
        }
    }

    static func protoVariant(_ variant: LauncherVariantKind) -> Stardust_Core_V1_LauncherVariant {
        switch variant {
        case .macos: .macos
        case .gpui: .gpui
        }
    }

    /// Converts a wire launcher-state message into the client model.
    static func mapLauncherState(_ dto: Stardust_Core_V1_LauncherStateResponse) -> LauncherDesignState {
        LauncherDesignState(
            alive: dto.alive,
            pid: dto.pid,
            variant: dto.alive ? modelVariant(dto.variant) : nil,
            startedAtMs: dto.startedAtMs,
            safeToStop: dto.safeToStop)
    }
}
