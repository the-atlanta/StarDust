//! Demo DiagnosticsService: нулевые очереди и фикстурный server_status
//! (ping сети не меряется — апстрима в demo нет).

use tonic::{Request, Response, Status};

use crate::paths::DataPaths;
use crate::proto::diagnostics_service_server::DiagnosticsService;
use crate::proto::{
    CrashHistoryResponse, DiagnosticsSnapshot, DrainReportInfo, Empty, PendingCrashesResponse,
    ServerStatusInfo, SupportBundleInfo,
};

#[derive(Clone)]
pub struct DemoDiagnosticsService {
    paths: DataPaths,
}

impl DemoDiagnosticsService {
    pub fn new(paths: DataPaths) -> Self {
        Self { paths }
    }

    fn demo_status() -> ServerStatusInfo {
        ServerStatusInfo {
            ping_ms: Some(42),
            online: Some(true),
            players_online: Some(7),
            players_max: Some(20),
            tps: Some(20.0),
            mspt: Some(8.5),
            last_update_secs: Some(3),
            player_names: vec!["DemoPlayer".to_string()],
            unavailable_reason: String::new(),
        }
    }
}

#[tonic::async_trait]
impl DiagnosticsService for DemoDiagnosticsService {
    async fn list_pending_crashes(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<PendingCrashesResponse>, Status> {
        Ok(Response::new(PendingCrashesResponse { crashes: Vec::new() }))
    }

    async fn retry_pending(&self, _request: Request<Empty>) -> Result<Response<DrainReportInfo>, Status> {
        Ok(Response::new(DrainReportInfo { sent: 0, dropped: 0 }))
    }

    async fn get_crash_analysis_history(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<CrashHistoryResponse>, Status> {
        Ok(Response::new(CrashHistoryResponse {
            unavailable_reason: String::new(),
            entries: vec![crate::proto::CrashAnalysisInfo {
                crash_id: "demo-crash-1".to_string(),
                status: "done".to_string(),
                text: "Не хватило памяти JVM\nПричина: OutOfMemoryError при загрузке чанков\nПоднимите память в настройках".to_string(),
                recorded_at_ms: 1_765_193_200_000,
                severity: "high".to_string(),
                summary: "Игра упала при загрузке мира".to_string(),
                source: "server".to_string(),
            }],
        }))
    }

    async fn get_support_bundle_info(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<SupportBundleInfo>, Status> {
        Ok(Response::new(SupportBundleInfo {
            core_log_path: self.paths.core_log().display().to_string(),
            data_dir: self.paths.root.display().to_string(),
            pending_crashes: 0,
            pending_sessions: 0,
            telemetry_queue: 0,
        }))
    }

    async fn get_diagnostics_snapshot(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<DiagnosticsSnapshot>, Status> {
        Ok(Response::new(DiagnosticsSnapshot {
            pending_crashes: 0,
            pending_sessions: 0,
            telemetry_queue: 0,
            degraded_secret_events: 0,
            server_status: Some(Self::demo_status()),
        }))
    }
}
