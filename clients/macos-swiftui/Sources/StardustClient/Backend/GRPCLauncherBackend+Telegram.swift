import GRPCCore
import GRPCNIOTransportHTTP2Posix

extension GRPCLauncherBackend {

    public func submitCode(_ code: String) async throws {
        var request = Stardust_Core_V1_SubmitCodeRequest()
        request.operationID = resolvedKeyStore.authOperationID
        request.code = code
        _ = try await withClient(rpc: "auth.submitCode", deadline: .seconds(.seconds(20))) { client, options in
            try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .submitCode(request: .init(message: request), options: options)
        }
    }

    public func startTelegramLink() async throws -> TelegramLink {
        let link = try await withClient(rpc: "auth.startTelegramLink", deadline: .seconds(.seconds(20))) { client, options in
            try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .startTelegramLink(request: .init(message: .init()), options: options)
        }
        return TelegramLink(code: link.code, botUsername: link.botUsername, deepLink: link.deepLink)
    }

    public func telegramLinked() async throws -> Bool {
        try await withClient(rpc: "auth.getAccountInfo", logSuccess: false, deadline: .seconds(.seconds(20))) { client, options in
            try await Stardust_Core_V1_AuthService.Client(wrapping: client)
                .getAccountInfo(request: .init(message: .init()), options: options)
                .telegramLinked
        }
    }
}
