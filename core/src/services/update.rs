//! Тонкий proto-адаптер UpdateService.

use std::pin::Pin;
use std::sync::Arc;

use futures_util::Stream;
use tonic::{Request, Response, Status};

use crate::operations::OperationRegistry;
use crate::proto::update_service_server::UpdateService;
use crate::proto::{
    CheckUpdateResponse, Empty, OperationSnapshot, OperationStarted, SubscribeOperationRequest,
    UpdateInfo as UpdateInfoProto,
};
use crate::services::error_map::{domain_to_status, snapshot_to_proto};
use crate::update::actor::UpdateActor;

#[derive(Clone)]
pub struct UpdateServiceImpl {
    update: UpdateActor,
    registry: Arc<OperationRegistry>,
}

impl UpdateServiceImpl {
    pub fn new(update: UpdateActor, registry: Arc<OperationRegistry>) -> Self {
        Self { update, registry }
    }
}

#[tonic::async_trait]
impl UpdateService for UpdateServiceImpl {
    async fn check_update(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<CheckUpdateResponse>, Status> {
        let info = self.update.check().await.map_err(domain_to_status)?;
        Ok(Response::new(CheckUpdateResponse {
            update: info.map(|info| UpdateInfoProto {
                version: info.version,
                channel: info.channel.as_str().to_string(),
                sha256: info.sha256,
                size: info.size,
                mandatory: info.mandatory,
            }),
        }))
    }

    async fn start_update(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<OperationStarted>, Status> {
        let op = self.update.start().await.map_err(domain_to_status)?;
        Ok(Response::new(OperationStarted { operation_id: op }))
    }

    async fn rollback_update(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<Empty>, Status> {
        self.update.rollback().await.map_err(domain_to_status)?;
        Ok(Response::new(Empty {}))
    }

    type SubscribeOperationStream =
        Pin<Box<dyn Stream<Item = Result<OperationSnapshot, Status>> + Send>>;

    async fn subscribe_operation(
        &self,
        request: Request<SubscribeOperationRequest>,
    ) -> Result<Response<Self::SubscribeOperationStream>, Status> {
        let req = request.into_inner();
        let rx = self
            .registry
            .subscribe(&req.operation_id, req.from_seq)
            .map_err(domain_to_status)?;
        let stream = futures_util::stream::unfold(rx, |mut receiver| async move {
            receiver.recv().await.map(|snap| {
                (Ok(snapshot_to_proto(&snap)), receiver)
            })
        });
        Ok(Response::new(Box::pin(stream)))
    }
}
