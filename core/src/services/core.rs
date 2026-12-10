use std::sync::Arc;

use tonic::{Request, Response, Status};

use crate::operations::OperationRegistry;
use crate::ports::secret::{SecretStore, SecretStoreStrength};
use crate::proto::core_service_server::CoreService;
use crate::proto::{Empty, HealthStatus, VersionInfo};
use crate::services::error_map::strength_to_proto;
use crate::{CORE_VERSION, PROTOCOL_VERSION};

#[derive(Clone)]
pub struct CoreServiceImpl {
    registry: Arc<OperationRegistry>,
    secret_store: Arc<dyn SecretStore>,
    demo_mode: bool,
    launch: Option<crate::minecraft::launch::LaunchActor>,
}

impl CoreServiceImpl {
    pub fn new(
        registry: Arc<OperationRegistry>,
        secret_store: Arc<dyn SecretStore>,
        demo_mode: bool,
        launch: Option<crate::minecraft::launch::LaunchActor>,
    ) -> Self {
        Self {
            registry,
            secret_store,
            demo_mode,
            launch,
        }
    }
}

impl std::fmt::Debug for CoreServiceImpl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CoreServiceImpl").finish_non_exhaustive()
    }
}

#[tonic::async_trait]
impl CoreService for CoreServiceImpl {
    async fn get_version(&self, _request: Request<Empty>) -> Result<Response<VersionInfo>, Status> {
        tracing::trace!(
            core = CORE_VERSION,
            protocol = PROTOCOL_VERSION,
            demo_mode = self.demo_mode,
            "handshake GetVersion"
        );
        Ok(Response::new(VersionInfo {
            core: CORE_VERSION.to_string(),
            protocol: PROTOCOL_VERSION.to_string(),
            demo_mode: Some(self.demo_mode),
        }))
    }

    async fn health(&self, _request: Request<Empty>) -> Result<Response<HealthStatus>, Status> {
        let strength = self.secret_store.strength();
        let degraded_reason = match strength {
            SecretStoreStrength::Strong => String::new(),
            SecretStoreStrength::DegradedFile => "degraded_file_secret_store".to_string(),
            SecretStoreStrength::Unavailable => "secret_store_unavailable".to_string(),
        };
        let active_operations = self.registry.active_count();
        let game_running = self.launch.as_ref().map(|launch| launch.is_running()).unwrap_or(false);
        Ok(Response::new(HealthStatus {
            serving: true,
            version: CORE_VERSION.to_string(),
            secret_store_strength: strength_to_proto(strength),
            busy_operations: self.registry.busy_kinds(),
            degraded_reason,
            safe_to_stop: active_operations == 0 && !game_running,
            active_operations,
            sync_operations: self.registry.busy_count("sync"),
            launch_operations: self.registry.busy_count("launch"),
            update_operations: self.registry.busy_count("update"),
            game_running,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::InMemorySecretStore;
    use crate::ports::SystemIdGen;

    fn test_impl() -> CoreServiceImpl {
        CoreServiceImpl::new(
            Arc::new(OperationRegistry::new(Arc::new(SystemIdGen))),
            Arc::new(InMemorySecretStore::default()),
            false,
            None,
        )
    }

    #[tokio::test]
    async fn get_version_returns_non_empty_versions() {
        let response = test_impl()
            .get_version(Request::new(Empty {}))
            .await
            .unwrap()
            .into_inner();

        assert!(!response.core.is_empty());
        assert!(!response.protocol.is_empty());
        assert_eq!(response.demo_mode, Some(false));
    }

    #[tokio::test]
    async fn get_version_reports_demo_mode_when_enabled() {
        let demo = CoreServiceImpl::new(
            Arc::new(OperationRegistry::new(Arc::new(SystemIdGen))),
            Arc::new(InMemorySecretStore::default()),
            true,
            None,
        );
        let response = demo
            .get_version(Request::new(Empty {}))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(response.demo_mode, Some(true));
    }

    #[tokio::test]
    async fn health_is_serving() {
        let response = test_impl()
            .health(Request::new(Empty {}))
            .await
            .unwrap()
            .into_inner();

        assert!(response.serving);
        assert_eq!(
            response.secret_store_strength,
            crate::proto::SecretStoreStrength::Strong as i32
        );
        assert!(response.degraded_reason.is_empty());
        assert!(response.safe_to_stop, "в покое останавливать безопасно");
        assert_eq!(response.active_operations, 0);
    }

    #[tokio::test]
    async fn health_safe_to_stop_false_while_operation_active() {
        let registry = Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)));
        let service = CoreServiceImpl::new(
            registry.clone(),
            Arc::new(InMemorySecretStore::default()),
            false,
            None,
        );
        let op = registry.register("sync");
        let busy = service.health(Request::new(Empty {})).await.unwrap().into_inner();
        assert!(!busy.safe_to_stop, "активная операция блокирует безопасный стоп");
        assert_eq!(busy.active_operations, 1);
        assert_eq!(busy.sync_operations, 1);
        assert_eq!(busy.launch_operations, 0);

        registry.finish(&op, "succeeded", None);
        let idle = service.health(Request::new(Empty {})).await.unwrap().into_inner();
        assert!(idle.safe_to_stop);
        assert_eq!(idle.active_operations, 0);
    }
}
