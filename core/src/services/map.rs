//! Тонкий proto-адаптер карты: эндпоинт локального прокси ядра.

use std::sync::Arc;

use tonic::{Request, Response};

use crate::map::MapProxy;
use crate::proto::map_service_server::MapService;
use crate::proto::{GetMapEndpointRequest, MapEndpointResponse};

#[derive(Clone)]
pub struct MapServiceImpl {
    map: Arc<MapProxy>,
}

impl MapServiceImpl {
    pub fn new(map: Arc<MapProxy>) -> Self {
        Self { map }
    }
}

#[tonic::async_trait]
impl MapService for MapServiceImpl {
    async fn get_map_endpoint(
        &self,
        _request: Request<GetMapEndpointRequest>,
    ) -> Result<Response<MapEndpointResponse>, tonic::Status> {
        let facts = self.map.endpoint().await;
        Ok(Response::new(MapEndpointResponse {
            enabled: facts.enabled,
            proxy_url: facts.proxy_url,
            unavailable_reason: facts.unavailable_reason,
        }))
    }
}
