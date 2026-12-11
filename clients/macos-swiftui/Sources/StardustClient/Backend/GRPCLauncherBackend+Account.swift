import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

/// `AccountService`: the core talks to the auth server and draws the model.
extension GRPCLauncherBackend {

    private func account<T: Sendable>(
        _ rpc: String, logSuccess: Bool = true,
        _ call: (Stardust_Core_V1_AccountService.Client<HTTP2ClientTransport.Posix>, CallOptions) async throws -> T
    ) async throws -> T {
        try await withClient(
            rpc: "account.\(rpc)", logSuccess: logSuccess, deadline: .seconds(.seconds(30))
        ) { client, options in
            try await call(Stardust_Core_V1_AccountService.Client(wrapping: client), options)
        }
    }

    public func accountProfile() async throws -> AccountProfile {
        let dto = try await account("getProfile") { client, options in
            try await client.getProfile(request: .init(message: .init()), options: options)
        }
        return Self.mapProfile(dto)
    }

    public func setNameStyle(badgeID: Int?, gradientID: Int?) async throws {
        var request = Stardust_Core_V1_SetNameStyleRequest()
        if let badgeID { request.badgeID = Int32(badgeID) }
        if let gradientID { request.gradientID = Int32(gradientID) }
        _ = try await account("setNameStyle") { client, options in
            try await client.setNameStyle(request: .init(message: request), options: options)
        }
    }

    public func changeUsername(_ name: String) async throws {
        var request = Stardust_Core_V1_ChangeUsernameRequest()
        request.newUsername = name
        _ = try await account("changeUsername") { client, options in
            try await client.changeUsername(request: .init(message: request), options: options)
        }
    }

    public func changePassword(current: String, new: String) async throws {
        var request = Stardust_Core_V1_ChangePasswordRequest()
        request.currentPassword = current
        request.newPassword = new
        _ = try await account("changePassword") { client, options in
            try await client.changePassword(request: .init(message: request), options: options)
        }
    }

    public func unlinkTelegram(password: String) async throws {
        var request = Stardust_Core_V1_PasswordRequest()
        request.password = password
        _ = try await account("unlinkTelegram") { client, options in
            try await client.unlinkTelegram(request: .init(message: request), options: options)
        }
    }

    public func deleteAccount(password: String) async throws {
        var request = Stardust_Core_V1_PasswordRequest()
        request.password = password
        _ = try await account("deleteAccount") { client, options in
            try await client.deleteAccount(request: .init(message: request), options: options)
        }
    }

    public func uploadSkin(png: Data, slim: Bool) async throws {
        var request = Stardust_Core_V1_UploadSkinRequest()
        request.png = png
        request.model = slim ? .slim : .classic
        _ = try await account("uploadSkin") { client, options in
            try await client.uploadSkin(request: .init(message: request), options: options)
        }
    }

    public func importSkin(source: String, keepSynced: Bool) async throws {
        var request = Stardust_Core_V1_ImportSkinRequest()
        request.source = source
        request.keepSynced = keepSynced
        _ = try await account("importSkin") { client, options in
            try await client.importSkin(request: .init(message: request), options: options)
        }
    }

    public func renderText(_ runs: [GameTextRun], scale: Int) async throws -> Data {
        var request = Stardust_Core_V1_RenderTextRequest()
        request.scale = UInt32(scale)
        request.runs = runs.map {
            var run = Stardust_Core_V1_TextRun()
            run.text = $0.text
            run.color = $0.color
            run.endColor = $0.end
            return run
        }
        return try await account("renderText", logSuccess: false) { client, options in
            try await client.renderText(request: .init(message: request), options: options)
        }.png
    }

    public func renderTurntable(
        _ render: PlayerRenderRequest, frames: Int,
        receive: @escaping @Sendable (TurntableFrame) async -> Void
    ) async throws {
        var player = Stardust_Core_V1_RenderPlayerRequest()
        player.yawDegrees = Float(render.yaw)
        player.pose = render.pose
        player.hideCape = render.hideCape
        if let skin = render.skin { player.skinPng = skin }
        if let slim = render.slim { player.model = slim ? .slim : .classic }
        player.width = UInt32(render.width)
        player.height = UInt32(render.height)
        var request = Stardust_Core_V1_RenderTurntableRequest()
        request.player = player
        request.frames = UInt32(frames)
        try await account("renderTurntable", logSuccess: false) { client, options in
            try await client.renderTurntable(request: .init(message: request), options: options) { response in
                for try await frame in response.messages {
                    await receive(TurntableFrame(
                        index: Int(frame.index), png: frame.png, hasCape: frame.hasCape_p))
                }
            }
        }
    }

    // MARK: - Mapping (exposed to tests)

    static func mapProfile(_ dto: Stardust_Core_V1_AccountProfile) -> AccountProfile {
        AccountProfile(
            username: dto.username, uuid: dto.uuid, isAdmin: dto.isAdmin,
            telegramLinked: dto.telegramLinked,
            banReason: dto.hasBanReason ? dto.banReason : nil,
            badges: dto.badges.map {
                .init(id: Int($0.id), emoji: $0.emoji, label: $0.label, color: $0.color)
            },
            gradients: dto.gradients.map {
                .init(id: Int($0.id), label: $0.label, start: $0.colorStart, end: $0.colorEnd)
            },
            activeBadgeID: dto.hasActiveBadgeID ? Int(dto.activeBadgeID) : nil,
            activeGradientID: dto.hasActiveGradientID ? Int(dto.activeGradientID) : nil,
            coins: dto.hasCoins ? Int(dto.coins) : nil,
            playtimeSeconds: dto.hasPlaytimeSecs ? Int(dto.playtimeSecs) : nil)
    }
}
