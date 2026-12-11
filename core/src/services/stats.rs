//! `ServerStatsService`: рейтинги сервера с сайта.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use crate::proto::server_stats_service_server::ServerStatsService;
use crate::proto::{
    Empty, GetPlayerAvatarRequest, LeaderboardEntry, Leaderboards, PlayerAvatar,
};
use crate::services::error_map::domain_to_status;
use crate::stats::{Entry, SiteStats};

#[derive(Clone)]
pub struct ServerStatsServiceImpl {
    stats: Arc<SiteStats>,
}

impl ServerStatsServiceImpl {
    pub fn new(stats: Arc<SiteStats>) -> Self {
        Self { stats }
    }
}

fn entries(list: Vec<Entry>) -> Vec<LeaderboardEntry> {
    list.into_iter()
        .map(|e| LeaderboardEntry { rank: e.rank, username: e.username, value: e.value })
        .collect()
}

#[tonic::async_trait]
impl ServerStatsService for ServerStatsServiceImpl {
    async fn get_leaderboards(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<Leaderboards>, Status> {
        let (boards, stale) = self.stats.leaderboards().await.map_err(domain_to_status)?;
        Ok(Response::new(Leaderboards {
            playtime: entries(boards.playtime),
            deaths: entries(boards.deaths),
            blocks_mined: entries(boards.blocks_mined),
            distance: entries(boards.distance),
            stale,
        }))
    }

    async fn get_player_avatar(
        &self,
        request: Request<GetPlayerAvatarRequest>,
    ) -> Result<Response<PlayerAvatar>, Status> {
        let png = self
            .stats
            .avatar(&request.into_inner().username)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(PlayerAvatar { png }))
    }
}
