//! Demo MinecraftService: игра — фикстурное состояние в памяти,
//! Java — фикстурный Temurin 21. Процесс не запускается никогда.

use std::pin::Pin;
use std::sync::Arc;

use futures_util::{Stream, StreamExt as _};
use tokio::sync::Mutex;
use tonic::{Request, Response, Status};

use super::{start_demo_operation, subscribe_operation_stream, OperationStream};
use crate::operations::OperationRegistry;
use crate::proto::minecraft_service_server::MinecraftService;
use crate::proto::{
    CancelLaunchRequest, Empty, GameState, JavaState, LaunchRequest, ListJavaRuntimesResponse,
    OperationStarted, PrepareLaunchResponse, SubscribeOperationRequest,
};

struct DemoGame {
    running: bool,
    operation_id: Option<String>,
}

#[derive(Clone)]
pub struct DemoMinecraftService {
    registry: Arc<OperationRegistry>,
    game: Arc<Mutex<DemoGame>>,
}

impl DemoMinecraftService {
    pub fn new(registry: Arc<OperationRegistry>) -> Self {
        Self {
            registry,
            game: Arc::new(Mutex::new(DemoGame { running: false, operation_id: None })),
        }
    }

    async fn game_state(&self) -> GameState {
        let guard = self.game.lock().await;
        GameState {
            state: if guard.running { "running".to_string() } else { "idle".to_string() },
            phase: if guard.running {
                "launch.running".to_string()
            } else {
                "launch.idle".to_string()
            },
            progress: if guard.running { 1.0 } else { 0.0 },
            operation_id: guard.operation_id.clone(),
            pid: if guard.running { 424242 } else { 0 },
            offline_stale: false,
            error: None,
            warnings: Vec::new(),
        }
    }

    fn java_state() -> JavaState {
        JavaState {
            ready: true,
            vendor: "temurin".to_string(),
            major: 21,
            path: "/demo/java/bin/java".to_string(),
            cve_warning: None,
            version_string: "21.0.5".to_string(),
            source: "managed".to_string(),
        }
    }
}

#[tonic::async_trait]
impl MinecraftService for DemoMinecraftService {
    async fn prepare_launch(
        &self,
        request: Request<LaunchRequest>,
    ) -> Result<Response<PrepareLaunchResponse>, Status> {
        let req = request.into_inner();
        Ok(Response::new(PrepareLaunchResponse {
            offline_stale: false,
            cache_age_ms: 0,
            mc_version: "1.21.1".to_string(),
            loader: req.loader,
            conflicts: vec!["conflict: voxy conflicts with distant_horizons".to_string()],
        }))
    }

    async fn launch(&self, _request: Request<LaunchRequest>) -> Result<Response<OperationStarted>, Status> {
        let operation_id = start_demo_operation(&self.registry, "launch", "launch.running");
        let mut guard = self.game.lock().await;
        guard.running = true;
        guard.operation_id = Some(operation_id.clone());
        Ok(Response::new(OperationStarted { operation_id }))
    }

    async fn cancel_launch(
        &self,
        request: Request<CancelLaunchRequest>,
    ) -> Result<Response<Empty>, Status> {
        let req = request.into_inner();
        self.registry.finish(&req.operation_id, "cancelled", None);
        let mut guard = self.game.lock().await;
        guard.running = false;
        guard.operation_id = None;
        Ok(Response::new(Empty {}))
    }

    async fn get_game_state(&self, _request: Request<Empty>) -> Result<Response<GameState>, Status> {
        Ok(Response::new(self.game_state().await))
    }

    type SubscribeGameStateStream = Pin<Box<dyn Stream<Item = Result<GameState, Status>> + Send>>;

    async fn subscribe_game_state(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<Self::SubscribeGameStateStream>, Status> {
        let current = self.game_state().await;
        let stream = futures_util::stream::once(async move { Ok(current) })
            .chain(futures_util::stream::pending());
        Ok(Response::new(Box::pin(stream)))
    }

    async fn get_java_state(&self, _request: Request<Empty>) -> Result<Response<JavaState>, Status> {
        Ok(Response::new(Self::java_state()))
    }

    async fn list_java_runtimes(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<ListJavaRuntimesResponse>, Status> {
        Ok(Response::new(ListJavaRuntimesResponse {
            runtimes: vec![
                Self::java_state(),
                JavaState {
                    vendor: "corretto".to_string(),
                    path: "/demo/java/corretto/bin/java".to_string(),
                    version_string: "21.0.4".to_string(),
                    ..Self::java_state()
                },
                JavaState {
                    vendor: "openjdk".to_string(),
                    major: 17,
                    path: "/usr/bin/java".to_string(),
                    version_string: "17.0.12".to_string(),
                    source: "system".to_string(),
                    ..Self::java_state()
                },
            ],
        }))
    }

    async fn ensure_java(&self, _request: Request<LaunchRequest>) -> Result<Response<JavaState>, Status> {
        Ok(Response::new(Self::java_state()))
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
