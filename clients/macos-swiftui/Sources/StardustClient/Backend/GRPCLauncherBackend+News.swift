import Foundation
import GRPCCore

/// News through the core (`NewsService`), post pictures included.
extension GRPCLauncherBackend {

    public func news() async throws -> [NewsPost] {
        try await withClient(rpc: "news.list") { client, options in
            try await Stardust_Core_V1_NewsService.Client(wrapping: client)
                .listNews(request: .init(message: .init()), options: options)
                .posts.map {
                    NewsPost(
                        id: $0.id, title: $0.title, markdown: $0.markdown, author: $0.author,
                        pinned: $0.pinned, createdAt: $0.createdAt)
                }
        }
    }

    public func newsImage(url: String) async throws -> Data {
        var request = Stardust_Core_V1_NewsImageRequest()
        request.url = url
        return try await withClient(rpc: "news.image") { client, options in
            try await Stardust_Core_V1_NewsService.Client(wrapping: client)
                .getNewsImage(request: .init(message: request), options: options)
                .data
        }
    }
}
