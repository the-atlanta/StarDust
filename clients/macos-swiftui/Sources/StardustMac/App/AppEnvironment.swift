import Foundation
import StardustClient

/// Process-level configuration parsed from arguments and the environment.
///
/// The app uses the mock backend when it is started with `--mock`, and can
/// serve a specific NDJSON log fixture from `STARDUST_MOCK_LOG_FIXTURE`.
struct AppEnvironment: Sendable, Equatable {
    /// Whether the process runs against the mock backend.
    let isMock: Bool
    /// An optional NDJSON log fixture for the mock backend.
    let logFixtureURL: URL?
    /// Which home-screen layout to show (1...21), for design comparison.
    ///
    /// Set with the `STARDUST_HOME_VARIANT` environment variable or the
    /// `--home-variant=<n>` argument; the permanent default is 20.
    let homeVariant: Int
    /// Which Regex control design the log toolbar shows (1...5).
    ///
    /// Set with `STARDUST_REGEX_VARIANT` or `--regex-variant=<n>`.
    let regexVariant: Int
    /// A home detail sheet to open at launch (`mods`/`players`), for screenshots.
    ///
    /// Set with `STARDUST_HOME_SHEET` or `--home-sheet=<mods|players>`.
    let homeSheet: String?
    /// Drops administrator access from the demo account, for screenshots of
    /// the no-access UI (the test-server selector must be absent entirely).
    ///
    /// Set with `STARDUST_MOCK_NO_ADMIN=1` or `--mock-no-admin`.
    let mockNoAdmin: Bool
    /// Slows mock operations down (AX tests need the progress window
    /// alive long enough to poll it): `--mock-slow-progress`.
    let mockSlowProgress: Bool
    /// Which server-endpoint scenario the demo plays: full data, 403,
    /// silent timeouts, or a partial payload.
    ///
    /// Set with `STARDUST_MOCK_SERVER` or `--mock-server=<mode>`.
    let mockServerMode: MockServerMode
    /// Which core-down splash design to show (1...5), default 3.
    let coreDownVariant: Int
    /// Core gRPC port override (`STARDUST_CORE_PORT`, Debug env only).
    let corePort: UInt16

    /// The configuration of the running process.
    ///
    /// Environment variables may reshape demo/test data (variants,
    /// mock scenarios, fixtures), so they are honoured only in Debug
    /// builds. Release builds ignore the environment completely;
    /// explicit CLI arguments (e.g. `--mock`) remain a user choice.
    static let current = AppEnvironment(
        arguments: CommandLine.arguments,
        environment: gatedEnvironment
    )

    /// Process environment in Debug; empty in Release.
    private static var gatedEnvironment: [String: String] {
        #if DEBUG
        ProcessInfo.processInfo.environment
        #else
        [:]
        #endif
    }

    /// Parses a configuration.
    ///
    /// - Parameters:
    ///   - arguments: The command-line arguments, including the process name.
    ///   - environment: The process environment.
    init(arguments: [String], environment: [String: String]) {
        isMock = arguments.contains("--mock")
        mockSlowProgress = arguments.contains("--mock-slow-progress")
        mockNoAdmin = arguments.contains("--mock-no-admin")
            || environment["STARDUST_MOCK_NO_ADMIN"] == "1"
        let serverModeArg = arguments
            .first { $0.hasPrefix("--mock-server=") }
            .flatMap { MockServerMode(rawValue: String($0.dropFirst("--mock-server=".count))) }
        mockServerMode = serverModeArg
            ?? environment["STARDUST_MOCK_SERVER"].flatMap(MockServerMode.init(rawValue:))
            ?? .available
        let coreDownArg = arguments
            .first { $0.hasPrefix("--core-down-variant=") }
            .flatMap { Int(String($0.dropFirst("--core-down-variant=".count))) }
        let rawCoreDown = coreDownArg ?? environment["STARDUST_CORE_DOWN_VARIANT"].flatMap(Int.init)
        coreDownVariant = (1...5).contains(rawCoreDown ?? 3) ? (rawCoreDown ?? 3) : 3
        let rawPort = environment["STARDUST_CORE_PORT"].flatMap(Int.init)
        corePort = rawPort.flatMap { (1...65535).contains($0) ? UInt16($0) : nil } ?? 47627
        logFixtureURL = environment["STARDUST_MOCK_LOG_FIXTURE"].map { URL(filePath: $0) }
        let argumentVariant = arguments
            .first { $0.hasPrefix("--home-variant=") }
            .flatMap { Int(String($0.dropFirst("--home-variant=".count))) }
        let raw = argumentVariant ?? environment["STARDUST_HOME_VARIANT"].flatMap(Int.init)
        homeVariant = (1...21).contains(raw ?? 20) ? (raw ?? 20) : 20
        let argumentRegex = arguments
            .first { $0.hasPrefix("--regex-variant=") }
            .flatMap { Int(String($0.dropFirst("--regex-variant=".count))) }
        let rawRegex = argumentRegex ?? environment["STARDUST_REGEX_VARIANT"].flatMap(Int.init)
        regexVariant = (1...5).contains(rawRegex ?? 3) ? (rawRegex ?? 3) : 3
        let argumentSheet = arguments
            .first { $0.hasPrefix("--home-sheet=") }
            .map { String($0.dropFirst("--home-sheet=".count)) }
        let sheet = argumentSheet ?? environment["STARDUST_HOME_SHEET"]
        homeSheet = (sheet == "mods" || sheet == "players") ? sheet : nil
    }

    /// Creates the backend selected by this configuration.

    func makeBackend() -> any LauncherBackend {
        if isMock {
            return MockLauncherBackend(
                logFixture: logFixtureURL,
                operationDelay: mockSlowProgress ? .seconds(1) : .milliseconds(400))
        }
        return GRPCLauncherBackend(port: corePort)
    }
}
