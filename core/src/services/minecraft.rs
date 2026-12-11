//! Тонкий proto-адаптер MinecraftService: LaunchActor + JavaResolver.
//! Токен ygg в ответах отсутствует по построению.

use std::pin::Pin;
use std::sync::Arc;

use futures_util::Stream;
use tonic::{Request, Response, Status};

use crate::java::resolver::{JavaResolver, JavaRuntime};
use crate::minecraft::launch::{required_java_major, LaunchActor, LaunchRequestDomain, LaunchSnapshot};
use crate::modpack::ModpackCore;
use crate::operations::OperationRegistry;
use crate::paths::InstanceKey;
use crate::proto::minecraft_service_server::MinecraftService;
use crate::java::resolver::JavaSource;
use crate::proto::{
    CancelLaunchRequest, Empty, GameState, JavaState, LaunchRequest, ListJavaRuntimesResponse,
    OperationSnapshot, OperationStarted, PrepareLaunchResponse, SubscribeOperationRequest,
};
use crate::services::error_map::{domain_to_status, snapshot_to_proto};

#[derive(Clone)]
pub struct MinecraftServiceImpl {
    launch: LaunchActor,
    registry: Arc<OperationRegistry>,
    java: Arc<JavaResolver>,
    modpack: Arc<ModpackCore>,
}

impl MinecraftServiceImpl {
    pub fn new(
        launch: LaunchActor,
        registry: Arc<OperationRegistry>,
        java: Arc<JavaResolver>,
        modpack: Arc<ModpackCore>,
    ) -> Self {
        Self { launch, registry, java, modpack }
    }
}

fn key_and_channel(req: &LaunchRequest) -> (InstanceKey, String) {
    (
        InstanceKey {
            server_id: req.server_id.clone(),
            build_key: req.build_key.clone(),
            loader: req.loader.clone(),
        },
        req.channel.clone(),
    )
}

fn game_snapshot_to_proto(snap: &LaunchSnapshot) -> GameState {
    GameState {
        state: snap.state.as_str().to_string(),
        phase: snap.phase.clone(),
        progress: snap.progress,
        operation_id: snap.operation_id.clone(),
        pid: snap.pid.map(|p| p as i64).unwrap_or(0),
        offline_stale: snap.offline_stale,
        error: snap.error.as_ref().map(crate::services::error_map::to_proto),
        warnings: snap.warnings.clone(),
    }
}

fn java_source_str(source: &JavaSource) -> &'static str {
    match source {
        JavaSource::Managed => "managed",
        JavaSource::System => "system",
        JavaSource::Custom { .. } => "custom",
    }
}

fn java_to_proto(runtime: &JavaRuntime) -> JavaState {
    JavaState {
        ready: true,
        vendor: runtime.vendor.clone(),
        major: runtime.major,
        path: runtime.java_bin.display().to_string(),
        cve_warning: runtime.cve_warning.clone(),
        version_string: runtime.version_string.clone(),
        source: java_source_str(&runtime.source).to_string(),
    }
}

#[tonic::async_trait]
impl MinecraftService for MinecraftServiceImpl {
    async fn prepare_launch(
        &self,
        request: Request<LaunchRequest>,
    ) -> Result<Response<PrepareLaunchResponse>, Status> {
        let req = request.into_inner();
        let (key, channel) = key_and_channel(&req);
        let info = self
            .launch
            .prepare_launch(LaunchRequestDomain { instance_key: key, channel })
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(PrepareLaunchResponse {
            offline_stale: info.offline_stale,
            cache_age_ms: info.cache_age_ms,
            mc_version: info.mc_version,
            loader: info.loader,
            conflicts: info.conflicts,
        }))
    }

    async fn launch(
        &self,
        request: Request<LaunchRequest>,
    ) -> Result<Response<OperationStarted>, Status> {
        let req = request.into_inner();
        let (key, channel) = key_and_channel(&req);
        let op = self
            .launch
            .launch(LaunchRequestDomain { instance_key: key, channel })
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(OperationStarted { operation_id: op }))
    }

    async fn cancel_launch(
        &self,
        request: Request<CancelLaunchRequest>,
    ) -> Result<Response<Empty>, Status> {
        self.launch
            .cancel(&request.into_inner().operation_id)
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(Empty {}))
    }

    async fn get_game_state(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<GameState>, Status> {
        Ok(Response::new(game_snapshot_to_proto(&self.launch.state().await)))
    }

    type SubscribeGameStateStream =
        Pin<Box<dyn Stream<Item = Result<GameState, Status>> + Send>>;

    async fn subscribe_game_state(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<Self::SubscribeGameStateStream>, Status> {
        let rx = self.launch.subscribe_state().await;
        let stream = futures_util::stream::unfold(rx, |mut receiver| async move {
            receiver.recv().await.map(|snap| {
                (Ok(game_snapshot_to_proto(&snap)), receiver)
            })
        });
        Ok(Response::new(Box::pin(stream)))
    }

    async fn get_java_state(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<JavaState>, Status> {
        let runtimes = self.java.list_runtimes().await.map_err(domain_to_status)?;
        match runtimes.into_iter().next() {
            Some(runtime) => Ok(Response::new(java_to_proto(&runtime))),
            None => Ok(Response::new(JavaState {
                ready: false,
                vendor: String::new(),
                major: 0,
                path: String::new(),
                cve_warning: None,
                version_string: String::new(),
                source: String::new(),
            })),
        }
    }

    async fn list_java_runtimes(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<ListJavaRuntimesResponse>, Status> {
        let runtimes = self.java.list_runtimes().await.map_err(domain_to_status)?;
        Ok(Response::new(ListJavaRuntimesResponse {
            runtimes: runtimes.iter().map(java_to_proto).collect(),
        }))
    }

    async fn ensure_java(
        &self,
        request: Request<LaunchRequest>,
    ) -> Result<Response<JavaState>, Status> {
        let req = request.into_inner();
        let (key, channel) = key_and_channel(&req);
        let info = match self.modpack.fetcher.state(&key).await.map_err(domain_to_status)? {
            Some(info) => info,
            None => self
                .modpack
                .fetcher
                .fetch(&key, &channel)
                .await
                .map_err(domain_to_status)?,
        };
        let runtime = self
            .java
            .resolve(required_java_major(&info.manifest.mc_version))
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(java_to_proto(&runtime)))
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
