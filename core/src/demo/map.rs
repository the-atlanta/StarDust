//! Demo MapService: в demo апстрим карты не дёргаем никогда.

use tonic::{Request, Response, Status};

use crate::proto::map_service_server::MapService;
use crate::proto::{GetMapEndpointRequest, MapEndpointResponse};

#[derive(Clone, Default)]
pub struct DemoMapService;

#[tonic::async_trait]
impl MapService for DemoMapService {
    async fn get_map_endpoint(
        &self,
        _request: Request<GetMapEndpointRequest>,
    ) -> Result<Response<MapEndpointResponse>, Status> {
        Ok(Response::new(MapEndpointResponse {
            enabled: false,
            proxy_url: String::new(),
            unavailable_reason: "map.demo_mode".to_string(),
        }))
    }
}
