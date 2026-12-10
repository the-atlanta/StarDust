//! Demo ModpackService: фикстурный манифест и тумблеры модов в памяти.

use std::collections::BTreeMap;
use std::sync::Arc;

use tokio::sync::Mutex;
use tonic::{Request, Response, Status};

use super::{start_demo_operation, subscribe_operation_stream, OperationStream, DEMO_TIMESTAMP_MS};
use crate::operations::OperationRegistry;
use crate::proto::modpack_service_server::ModpackService;
use crate::proto::{
    Empty, GetInstanceRequest, ManifestState, ModChoiceInfo, ModChoicesResponse,
    OperationStarted, SelectProfileRequest, SetModEnabledRequest, SetModEnabledResponse,
    SubscribeOperationRequest, SyncNowRequest,
};

struct DemoChoices {
    enabled: BTreeMap<String, bool>,
    generation: u64,
}

const DEMO_MODS: [(&str, &str); 3] = [
    ("sodium", "mods/sodium.jar"),
    ("voxy", "mods/voxy.jar"),
    ("distant_horizons", "mods/distant_horizons.jar"),
];

#[derive(Clone)]
pub struct DemoModpackService {
    registry: Arc<OperationRegistry>,
    choices: Arc<Mutex<DemoChoices>>,
}

impl DemoModpackService {
    pub fn new(registry: Arc<OperationRegistry>) -> Self {
        Self {
            registry,
            choices: Arc::new(Mutex::new(DemoChoices {
                enabled: DEMO_MODS
                    .iter()
                    .map(|(id, _)| (id.to_string(), true))
                    .collect(),
                generation: 1,
            })),
        }
    }
}

#[tonic::async_trait]
impl ModpackService for DemoModpackService {
    async fn get_manifest_state(
        &self,
        request: Request<GetInstanceRequest>,
    ) -> Result<Response<ManifestState>, Status> {
        let req = request.into_inner();
        Ok(Response::new(ManifestState {
            server_id: req.server_id,
            channel: "stable".to_string(),
            build_key: req.build_key,
            fetched_at_ms: DEMO_TIMESTAMP_MS as u64,
            cache_age_ms: 0,
            offline: false,
            loader: req.loader,
            mc_version: "1.21.1".to_string(),
        }))
    }

    async fn get_mod_choices(
        &self,
        _request: Request<GetInstanceRequest>,
    ) -> Result<Response<ModChoicesResponse>, Status> {
        let guard = self.choices.lock().await;
        let choices = DEMO_MODS
            .iter()
            .map(|(mod_id, path)| ModChoiceInfo {
                mod_id: mod_id.to_string(),
                path: path.to_string(),
                enabled: guard.enabled.get(*mod_id).copied().unwrap_or(true),
                present: true,
            })
            .collect();
        Ok(Response::new(ModChoicesResponse {
            generation: guard.generation,
            choices,
        }))
    }

    async fn set_mod_enabled(
        &self,
        request: Request<SetModEnabledRequest>,
    ) -> Result<Response<SetModEnabledResponse>, Status> {
        let req = request.into_inner();
        let mut guard = self.choices.lock().await;
        guard.enabled.insert(req.mod_id, req.enabled);
        guard.generation += 1;
        Ok(Response::new(SetModEnabledResponse {
            generation: guard.generation,
            queued: false,
        }))
    }

    async fn select_profile(&self, _request: Request<SelectProfileRequest>) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }

    async fn sync_now(&self, _request: Request<SyncNowRequest>) -> Result<Response<OperationStarted>, Status> {
        Ok(Response::new(OperationStarted {
            operation_id: start_demo_operation(&self.registry, "sync", "sync.succeeded"),
        }))
    }

    type SubscribeOperationStream = OperationStream;

    async fn subscribe_operation(
        &self,
        request: Request<SubscribeOperationRequest>,
    ) -> Result<Response<Self::SubscribeOperationStream>, Status> {
        let req = request.into_inner();
        subscribe_operation_stream(&self.registry, &req.operation_id, req.from_seq)
    }
}
