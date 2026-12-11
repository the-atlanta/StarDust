import Foundation

/// Demo content shown until the core exposes the corresponding APIs.
///
/// Every value mirrors the shape of a future core response, so replacing a
/// source with a real RPC only changes where the data comes from.
enum SampleData {
    static let account = Account(
        username: "Nikki",
        uuid: "6f6a1c2e4a7b4c9d8e0f1a2b3c4d5e6f",
        badge: "✦",
        isAdmin: true,
        telegramLinked: true
    )

    static let build = BuildInfo(
        name: "Stardust",
        version: "0.4.9",
        minecraft: "1.21.1",
        loader: "NeoForge 21.1.234",
        modCount: 142,
        size: "2.4 GB"
    )

    static let mods: [ModItem] = [
        ModItem(name: "Sodium", summary: String(localized: "Renderer optimization"), sizeMB: 1.4, isOptional: false, isEnabled: true, profile: .performance),
        ModItem(name: "Iris Shaders", summary: String(localized: "Shader support"), sizeMB: 12.8, isOptional: true, isEnabled: true, profile: .quality),
        ModItem(name: "Distant Horizons", summary: String(localized: "Distant level of detail"), sizeMB: 8.1, isOptional: true, isEnabled: true, profile: .quality, conflictsWith: ["Voxy"]),
        ModItem(name: "Voxy", summary: String(localized: "Alternative LOD renderer"), sizeMB: 6.7, isOptional: true, isEnabled: false, profile: .quality, conflictsWith: ["Distant Horizons"]),
        ModItem(name: "Lithium", summary: String(localized: "Game logic optimization"), sizeMB: 0.9, isOptional: false, isEnabled: true, profile: .performance),
        ModItem(name: "FancyMenu", summary: String(localized: "Menu customization"), sizeMB: 3.2, isOptional: true, isEnabled: false, profile: nil),
        ModItem(name: "Better Clouds", summary: String(localized: "Nicer clouds"), sizeMB: 2.1, isOptional: true, isEnabled: false, profile: .quality),
        ModItem(name: "AsyncParticles", summary: String(localized: "Asynchronous particles"), sizeMB: 0.4, isOptional: true, isEnabled: true, profile: .performance),
        ModItem(name: "Continuity", summary: String(localized: "Connected textures"), sizeMB: 1.1, isOptional: true, isEnabled: true, profile: .quality),
        ModItem(name: "ModMenu", summary: String(localized: "Mod list menu"), sizeMB: 0.7, isOptional: false, isEnabled: true, profile: nil),
    ]

    static let shaders: [ShaderPack] = [
        ShaderPack(name: "Complementary Reimagined", author: "EminGT", downloads: "42M", isInstalled: true),
        ShaderPack(name: "BSL Shaders", author: "capttatsu", downloads: "31M", isInstalled: false),
        ShaderPack(name: "Solas Shader", author: "septonious", downloads: "5M", isInstalled: false),
        ShaderPack(name: "Photon Shader", author: "SixthSurge", downloads: "9M", isInstalled: false),
    ]

    static let resourcePacks: [ResourcePack] = [
        ResourcePack(name: "Fresh Animations", author: "FreshLX", size: "18 MB", isInstalled: true),
        ResourcePack(name: "Vanilla Tweaks", author: "Xisumavoid", size: "6 MB", isInstalled: true),
        ResourcePack(name: "Stay True", author: "Fred", size: "12 MB", isInstalled: false),
    ]

    static let news: [NewsItem] = [
        NewsItem(
            title: String(localized: "Build 0.4.9: new mods and fixes"),
            body: demoPost,
            date: String(localized: "Today"),
            author: "Nikki",
            isPinned: true,
            isRead: false
        ),
        NewsItem(
            title: String(localized: "Season 2 has started"),
            body: String(localized: "Last season's stats are archived and the leaderboards are reset. Thank you to everyone who played: season 1 had 128 players and 9,400 hours online."),
            date: String(localized: "Yesterday"),
            author: "Nikki",
            isPinned: false,
            isRead: false
        ),
        NewsItem(
            title: String(localized: "A new macOS client"),
            body: String(localized: "We are rewriting the launcher in native SwiftUI. The old interface stays available while the new one takes shape."),
            date: String(localized: "3 days ago"),
            author: "Nikki",
            isPinned: false,
            isRead: true
        ),
    ]

    static let server = ServerStatus(
        isOnline: true,
        host: "play.stardust-mc.xyz",
        players: ["Nikki", "Steve", "Alex", "Kai", "Mira", "Dima", "Lera", "Sasha"],
        maxPlayers: 20,
        pingMs: 42,
        tps: 19.8,
        mspt: 24.3,
        rssMB: 486,
        uptime: String(localized: "6 d 4 h")
    )

    /// A partially switched-off payload (mock ``MockServerMode/partial``):
    /// only players + ping are sent; TPS/MSPT/RSS/uptime/max are absent.
    static let partialServer = ServerStatus(
        isOnline: true,
        host: "",
        players: ["Nikki", "Steve", "Alex", "Kai", "Mira", "Dima", "Lera", "Sasha"],
        pingMs: 42
    )

    /// The draft (admin) test server in demo mode: fewer players, snappier
    /// ping. Its ``ServerStatus/host`` is never shown in the UI.
    static let testServer = ServerStatus(
        isOnline: true,
        host: "",
        players: ["Nikki", "Kai"],
        maxPlayers: 20,
        pingMs: 12,
        tps: 20.0,
        mspt: 9.8,
        rssMB: 128,
        uptime: String(localized: "2 h 14 m")
    )

    static let crashes: [CrashEntry] = [
        CrashEntry(
            date: String(localized: "Today, 18:42"),
            summary: String(localized: "Crash when leaving a world"),
            cause: String(localized: "Voxy and Distant Horizons both render distant chunks."),
            suggestion: String(localized: "Disable one of the mods in the Quality profile and restart the game."),
            severity: .high,
            aiStatus: .done
        ),
        CrashEntry(
            date: String(localized: "Yesterday, 22:10"),
            summary: "OutOfMemoryError",
            cause: String(localized: "4 GB was allocated, but the build needs more."),
            suggestion: String(localized: "Raise memory to 6-8 GB in the game settings."),
            severity: .medium,
            aiStatus: .done
        ),
        CrashEntry(
            date: String(localized: "3 days ago"),
            summary: String(localized: "Shader load error"),
            cause: String(localized: "The shader pack file is corrupted."),
            suggestion: String(localized: "Download Complementary Reimagined again."),
            severity: .low,
            aiStatus: .failed
        ),
    ]
}
