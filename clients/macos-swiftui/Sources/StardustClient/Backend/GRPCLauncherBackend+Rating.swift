import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2Posix

extension GRPCLauncherBackend {

    public func serverRating() async throws -> ServerRating {
        try await withClient(rpc: "stats.getLeaderboards", deadline: .seconds(.seconds(20))) { client, options in
            Self.mapRating(try await Stardust_Core_V1_ServerStatsService.Client(wrapping: client)
                .getLeaderboards(request: .init(message: .init()), options: options))
        }
    }

    public func playerAvatar(username: String) async throws -> Data {
        var request = Stardust_Core_V1_GetPlayerAvatarRequest()
        request.username = username
        return try await withClient(rpc: "stats.getPlayerAvatar", logSuccess: false, deadline: .seconds(.seconds(20))) { client, options in
            try await Stardust_Core_V1_ServerStatsService.Client(wrapping: client)
                .getPlayerAvatar(request: .init(message: request), options: options).png
        }
    }

    static func mapRating(_ dto: Stardust_Core_V1_Leaderboards) -> ServerRating {
        func entries(_ list: [Stardust_Core_V1_LeaderboardEntry]) -> [ServerRating.Entry] {
            list.map { .init(rank: Int($0.rank), username: $0.username, value: $0.value) }
        }
        return ServerRating(
            boards: [
                .playtime: entries(dto.playtime), .deaths: entries(dto.deaths),
                .blocksMined: entries(dto.blocksMined), .distance: entries(dto.distance),
            ],
            stale: dto.stale)
    }
}
