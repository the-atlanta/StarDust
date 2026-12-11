import Foundation
import StardustClient

/// Builds the monospaced developer-information dump shown in Settings
/// while Developer mode is on. Every field comes from live state;
/// anything the backend has not reported yet is an honest "—".
///
/// GROW-ONLY RULE (owner directive, shared with the GPUI client):
/// the dump schema is unified across clients — common keys first in
/// the order below (app, core, session, build, data, data_dir, os/
/// arch, deps), client-specific keys after them. New fields may only
/// be appended; existing keys must not be removed or renamed without
/// a direct owner instruction.
@MainActor
enum SettingsDeveloperInfo {

    /// Library versions pinned in Package.resolved.
    static let libraryVersions: [(String, String)] = [
        ("grpc-swift", "2.4.4"),
        ("grpc-swift-protobuf", "2.5.0"),
        ("swift-protobuf", "1.42.1"),
    ]

    /// The client's configured core endpoint (default gRPC port).
    static let coreAddress = "127.0.0.1:47627"

    /// One `key: value` line per fact, aligned for monospaced reading.
    /// Key order is the unified cross-client schema (see type doc) —
    /// a unit test pins it.
    static func lines(app: AppState) -> [String] {
        let bundle = Bundle.main
        let version = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "—"
        let build = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "—"
        let core = app.coreVersion
        let buildInfo = app.launchBuild
        let source = app.achievementsResult?.source
        let operation: String = {
            if app.launchState.isBusy {
                return app.launchProgress?.phase ?? "running"
            }
            return "idle"
        }()
        let operationError: String = {
            if case .failed(let reason) = app.launchState {
                let phase = app.launchProgress?.phase ?? "—"
                return "\(phase): \(reason)"
            }
            return "—"
        }()
        // Common schema (shared with GPUI), in order.
        let common: [(String, String)] = [
            ("app.version", "\(version) (\(build))"),
            ("app.channel", channel),
            ("core.version", core?.core ?? "—"),
            ("core.protocol", core?.protocolVersion ?? "—"),
            ("core.change_id", "—"),
            ("core.demo_mode", core.map { $0.demoMode ? "true" : "false" } ?? "—"),
            ("core.connection.state", app.isMock ? "mock" : (core == nil ? "unavailable" : "connected")),
            ("core.connection.address", app.isMock ? "mock (in-process)" : coreAddress),
            ("core.connection.ping_ms", app.server.pingMs.map(String.init) ?? "—"),
            ("session.username", app.account.username),
            ("session.authenticated", sessionState(app)),
            ("build.name", buildInfo?.name ?? "—"),
            ("build.minecraft", buildInfo?.minecraft ?? "—"),
            ("build.loader", buildInfo?.loader ?? "—"),
            ("build.mods", app.isMock ? "\(app.mods.count)" : "—"),
            ("build.channel", "—"),
            ("data.mode", app.isDemoMode ? "demo" : "real"),
            ("data_dir.app", appDataDir),
            ("data_dir.core", "—"),
            ("os", ProcessInfo.processInfo.operatingSystemVersionString),
            ("arch", architecture),
        ]
        let deps: [(String, String)] = libraryVersions.map { ("deps.\($0.0)", $0.1) }
        // Client-specific tail (macOS), after the common schema.
        let tail: [(String, String)] = [
            ("deploy.target", "macOS 26.0"),
            ("achievements.available", app.achievementsTabVisible ? "true" : "false"),
            ("achievements.source", source.map(sourceName) ?? "—"),
            ("skin.model", "—"),
            ("operation", operation),
            ("operation.errors", operationError),
            ("developer.mode", "on"),
            ("logs.ingest_state", app.logIngestState),
        ]
        let allRows = common + deps + tail
        let keyWidth = allRows.map(\.0.count).max() ?? 0
        return allRows.map { key, value in
            key + String(repeating: " ", count: keyWidth - key.count) + ": " + value
        }
    }

    /// The whole dump as one copyable text.
    static func text(app: AppState) -> String {
        lines(app: app).joined(separator: "\n")
    }

    private static var channel: String {
        #if DEBUG
        "debug"
        #else
        "release"
        #endif
    }

    private static var architecture: String {
        #if arch(arm64)
        "arm64"
        #elseif arch(x86_64)
        "x86_64"
        #else
        "unknown"
        #endif
    }

    private static var appDataDir: String {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("com.stardust.launcher").path ?? "—"
    }

    private static func sessionState(_ app: AppState) -> String {
        if let session = app.session {
            return session.authenticated ? "true" : "false"
        }
        return app.isMock ? "true (mock)" : "—"
    }

    private static func sourceName(_ source: AchievementsSource) -> String {
        switch source {
        case .demo: "demo"
        case .server: "server"
        case .unavailable: "unavailable"
        }
    }
}
