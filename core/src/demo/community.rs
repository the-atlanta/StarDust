//! Demo-фикстуры новостей и рейтинга: в сеть не ходят.

use tonic::{Request, Response, Status};

use crate::proto::news_service_server::NewsService;
use crate::proto::server_stats_service_server::ServerStatsService;
use crate::proto::{
    Empty, GetPlayerAvatarRequest, LeaderboardEntry, Leaderboards, NewsImage, NewsImageRequest,
    NewsList, NewsPost, PlayerAvatar,
};

pub struct DemoNewsService;

fn post(id: i64, title: &str, markdown: &str, pinned: bool, created_at: &str) -> NewsPost {
    NewsPost {
        id,
        title: title.to_string(),
        markdown: markdown.to_string(),
        author: "Stardust".to_string(),
        pinned,
        created_at: created_at.to_string(),
    }
}

#[tonic::async_trait]
impl NewsService for DemoNewsService {
    async fn list_news(&self, _: Request<Empty>) -> Result<Response<NewsList>, Status> {
        Ok(Response::new(NewsList {
            posts: vec![
                post(2, "Новая сборка", "Демо-новость: обновили моды и исправили вылеты.", true, "2026-12-10T12:00:00Z"),
                post(1, "Сезон открыт", "Демо-новость: статистика прошлого сезона в архиве.", false, "2026-12-01T12:00:00Z"),
            ],
        }))
    }

    async fn get_news_image(&self, _: Request<NewsImageRequest>) -> Result<Response<NewsImage>, Status> {
        Err(Status::not_found("news.image_not_found"))
    }
}

pub struct DemoServerStatsService;

fn board(values: [u64; 3]) -> Vec<LeaderboardEntry> {
    ["DemoPlayer", "Steve", "Alex"]
        .iter()
        .zip(values)
        .zip(1..)
        .map(|((name, value), rank)| LeaderboardEntry { rank, username: name.to_string(), value })
        .collect()
}

#[tonic::async_trait]
impl ServerStatsService for DemoServerStatsService {
    async fn get_leaderboards(&self, _: Request<Empty>) -> Result<Response<Leaderboards>, Status> {
        Ok(Response::new(Leaderboards {
            playtime: board([432_000, 360_000, 180_000]),
            deaths: board([41, 27, 12]),
            blocks_mined: board([182_400, 120_050, 64_000]),
            distance: board([92_000_000, 51_000_000, 23_000_000]),
            stale: false,
        }))
    }

    async fn get_player_avatar(&self, _: Request<GetPlayerAvatarRequest>) -> Result<Response<PlayerAvatar>, Status> {
        Err(Status::not_found("stats.avatar_not_found"))
    }
}
