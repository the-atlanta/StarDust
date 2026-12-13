//! Тонкий proto-адаптер супервизора лаунчеров.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use crate::error::{DomainError, ErrorKind};
use crate::launcher_supervisor::{LauncherSupervisor, LauncherVariantKind};
use crate::proto::launcher_service_server::LauncherService;
use crate::proto::{
    GetLauncherStateRequest, KillLauncherRequest, KillLauncherResponse, LaunchLauncherRequest,
    LaunchLauncherResponse, LauncherStateResponse, LauncherVariant, RegisterLauncherRequest,
    RegisterLauncherResponse, SwitchLauncherRequest, SwitchLauncherResponse,
};
use crate::services::error_map::domain_to_status;

#[derive(Clone)]
pub struct LauncherServiceImpl {
    supervisor: Arc<LauncherSupervisor>,
}

impl LauncherServiceImpl {
    pub fn new(supervisor: Arc<LauncherSupervisor>) -> Self {
        Self { supervisor }
    }

    pub(crate) fn supervisor(&self) -> Arc<LauncherSupervisor> {
        self.supervisor.clone()
    }

    /// Супервизор из env-конфига ядра (пути STARDUST_LAUNCHER_PATH_*),
    /// состояние — в `<data_dir>/launcher/state.json`.
    pub fn from_deps(
        registry: Arc<crate::operations::OperationRegistry>,
        launch: crate::minecraft::launch::LaunchActor,
        data_root: &std::path::Path,
    ) -> Self {
        Self::new(LauncherSupervisor::from_env(registry, Some(launch), data_root))
    }
}

/// Серверный транспорт для `serve_with_listener` (lib.rs держим ≤300 строк).
pub fn launcher_server(
    svc: LauncherServiceImpl,
) -> crate::proto::launcher_service_server::LauncherServiceServer<LauncherServiceImpl> {
    crate::proto::launcher_service_server::LauncherServiceServer::new(svc)
}

fn variant_to_proto(variant: Option<LauncherVariantKind>) -> i32 {
    match variant {
        Some(LauncherVariantKind::Macos) => LauncherVariant::Macos as i32,
        Some(LauncherVariantKind::Gpui) => LauncherVariant::Gpui as i32,
        Some(LauncherVariantKind::Winui) => LauncherVariant::Winui as i32,
        None => LauncherVariant::Unspecified as i32,
    }
}

fn variant_from_proto(value: i32) -> Result<LauncherVariantKind, Status> {
    match value {
        v if v == LauncherVariant::Macos as i32 => Ok(LauncherVariantKind::Macos),
        v if v == LauncherVariant::Gpui as i32 => Ok(LauncherVariantKind::Gpui),
        v if v == LauncherVariant::Winui as i32 => Ok(LauncherVariantKind::Winui),
        _ => Err(domain_to_status(DomainError::new(
            ErrorKind::InvalidInput,
            "launcher.bad_variant",
            false,
        ))),
    }
}

#[tonic::async_trait]
impl LauncherService for LauncherServiceImpl {
    async fn launch_launcher(
        &self,
        request: Request<LaunchLauncherRequest>,
    ) -> Result<Response<LaunchLauncherResponse>, Status> {
        let kind = variant_from_proto(request.into_inner().variant)?;
        let (pid, variant) = self.supervisor.launch(kind).map_err(domain_to_status)?;
        Ok(Response::new(LaunchLauncherResponse {
            pid,
            variant: variant_to_proto(Some(variant)),
        }))
    }

    async fn kill_launcher(
        &self,
        request: Request<KillLauncherRequest>,
    ) -> Result<Response<KillLauncherResponse>, Status> {
        let killed = self
            .supervisor
            .kill(request.into_inner().force)
            .map_err(domain_to_status)?;
        Ok(Response::new(KillLauncherResponse { killed }))
    }

    async fn get_launcher_state(
        &self,
        _request: Request<GetLauncherStateRequest>,
    ) -> Result<Response<LauncherStateResponse>, Status> {
        let view = self.supervisor.state_view();
        Ok(Response::new(LauncherStateResponse {
            alive: view.alive,
            pid: view.pid,
            variant: variant_to_proto(view.variant),
            started_at_ms: view.started_at_ms,
            safe_to_stop: view.safe_to_stop,
        }))
    }

    async fn switch_launcher(
        &self,
        request: Request<SwitchLauncherRequest>,
    ) -> Result<Response<SwitchLauncherResponse>, Status> {
        let inner = request.into_inner();
        let kind = variant_from_proto(inner.variant)?;
        let outcome = self
            .supervisor
            .switch_to(kind, inner.force)
            .map_err(domain_to_status)?;
        Ok(Response::new(SwitchLauncherResponse {
            pid: outcome.pid,
            variant: variant_to_proto(Some(outcome.variant)),
            killed_previous: outcome.killed_previous,
        }))
    }

    async fn register_launcher(
        &self,
        request: Request<RegisterLauncherRequest>,
    ) -> Result<Response<RegisterLauncherResponse>, Status> {
        let inner = request.into_inner();
        let kind = variant_from_proto(inner.variant)?;
        let pid = i32::try_from(inner.pid).map_err(|_| {
            domain_to_status(DomainError::new(
                ErrorKind::InvalidInput,
                "launcher.bad_pid",
                false,
            ))
        })?;
        let (pid, variant) = self.supervisor.register(pid, kind).map_err(domain_to_status)?;
        Ok(Response::new(RegisterLauncherResponse {
            pid,
            variant: variant_to_proto(Some(variant)),
        }))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::launcher_supervisor::LauncherPaths;
    use crate::operations::OperationRegistry;
    use crate::ports::SystemIdGen;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn fake(dir: &std::path::Path, name: &str) -> PathBuf {
        let script = dir.join(name);
        std::fs::write(&script, "#!/bin/sh\ntrap 'kill $!; exit' TERM\nsleep 30 &\nwait\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[tokio::test]
    async fn switch_and_register_over_service() {
        let dir = std::env::temp_dir().join(format!("stardust-launcher-svc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let supervisor = Arc::new(LauncherSupervisor::new(
            Arc::new(OperationRegistry::new(Arc::new(SystemIdGen))),
            None,
            LauncherPaths { macos: fake(&dir, "fake-macos"), gpui: fake(&dir, "fake-gpui"), winui: dir.join("fake-winui") },
            &dir,
        ));
        let svc = LauncherServiceImpl::new(supervisor.clone());

        let launched = svc
            .launch_launcher(Request::new(LaunchLauncherRequest {
                variant: LauncherVariant::Macos as i32,
            }))
            .await
            .unwrap()
            .into_inner();
        assert!(launched.pid > 0);

        let switched = svc
            .switch_launcher(Request::new(SwitchLauncherRequest {
                variant: LauncherVariant::Gpui as i32,
                force: false,
            }))
            .await
            .unwrap()
            .into_inner();
        assert!(switched.killed_previous);
        assert_eq!(switched.variant, LauncherVariant::Gpui as i32);
        assert_ne!(switched.pid, launched.pid);

        let state = svc
            .get_launcher_state(Request::new(GetLauncherStateRequest {}))
            .await
            .unwrap()
            .into_inner();
        assert!(state.alive);
        assert_eq!(state.pid, switched.pid);
        assert!(state.safe_to_stop);

        // Повторная регистрация того же pid идемпотентна; плохой вариант — typed отказ.
        let reg = svc
            .register_launcher(Request::new(RegisterLauncherRequest {
                pid: switched.pid,
                variant: LauncherVariant::Gpui as i32,
            }))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(reg.pid, switched.pid);
        assert!(svc
            .switch_launcher(Request::new(SwitchLauncherRequest {
                variant: LauncherVariant::Unspecified as i32,
                force: false,
            }))
            .await
            .is_err());

        assert!(supervisor.kill(true).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
