//! Live AchievementsService — честный стаб до обновления auth-сервера
//! и мода: сеть не дёргаем, эндпоинт не выдумываем, вкладка достижений
//! в live-режиме скрыта (source=unavailable).

use tonic::{Request, Response, Status};

use crate::proto::achievements_service_server::AchievementsService;
use crate::proto::{AchievementsResponse, AchievementsSource, GetAchievementsRequest};

pub const ACHIEVEMENTS_NOT_UPDATED_REASON: &str = "achievements.server_not_updated";

#[derive(Clone, Default)]
pub struct AchievementsServiceImpl;

#[tonic::async_trait]
impl AchievementsService for AchievementsServiceImpl {
    async fn get_achievements(
        &self,
        _request: Request<GetAchievementsRequest>,
    ) -> Result<Response<AchievementsResponse>, Status> {
        Ok(Response::new(AchievementsResponse {
            items: Vec::new(),
            source: AchievementsSource::Unavailable as i32,
            unavailable_reason: ACHIEVEMENTS_NOT_UPDATED_REASON.to_string(),
        }))
    }
}
