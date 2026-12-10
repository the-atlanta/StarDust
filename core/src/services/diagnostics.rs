//! Тонкий proto-адаптер diagnostics: очереди pending и drain.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use crate::backend::BackendClient;
use crate::diagnostics::queue::{PendingQueues, PendingState};
use crate::diagnostics::server_status::{fetch_server_status, ServerStatusInfo as DomainServerStatus};
use crate::diagnostics::telemetry::TelemetryUploader;
use crate::diagnostics::CrashCollector;
use crate::paths::DataPaths;
use crate::ports::secret::{SecretStore, SecretStoreStrength};
use crate::proto::diagnostics_service_server::DiagnosticsService;
use crate::proto::{
    CrashHistoryResponse, DiagnosticsSnapshot, DrainReportInfo, Empty, PendingCrashInfo,
    PendingCrashesResponse, ServerStatusInfo, SupportBundleInfo,
};
use crate::services::error_map::domain_to_status;

#[derive(Clone)]
pub struct DiagnosticsServiceImpl {
    queues: Arc<PendingQueues>,
    collector: Arc<CrashCollector>,
    telemetry: Arc<TelemetryUploader>,
    paths: DataPaths,
    secret_store: Arc<dyn SecretStore>,
    backend: Arc<BackendClient>,
    server_base_url: String,
    server_api_legacy: bool,
}

impl DiagnosticsServiceImpl {
    pub fn new(
        queues: Arc<PendingQueues>,
        collector: Arc<CrashCollector>,
        telemetry: Arc<TelemetryUploader>,
        paths: DataPaths,
        secret_store: Arc<dyn SecretStore>,
        backend: Arc<BackendClient>,
        server_base_url: String,
        server_api_legacy: bool,
    ) -> Self {
        Self {
            queues,
            collector,
            telemetry,
            paths,
            secret_store,
            backend,
            server_base_url,
            server_api_legacy,
        }
    }

    async fn server_status(&self) -> ServerStatusInfo {
        let domain: DomainServerStatus =
            fetch_server_status(&self.backend, &self.server_base_url, self.server_api_legacy).await;
        ServerStatusInfo {
            ping_ms: domain.ping_ms,
            online: domain.online,
            players_online: domain.players_online,
            players_max: domain.players_max,
            tps: domain.tps,
            mspt: domain.mspt,
            last_update_secs: domain.last_update_secs,
            player_names: domain.player_names,
            unavailable_reason: domain.unavailable_reason,
        }
    }

    async fn counts(&self) -> Result<(u64, u64, u64), Status> {
        let crashes = self.queues.list_crashes().await.map_err(domain_to_status)?;
        let sessions = self.queues.list_sessions().await.map_err(domain_to_status)?;
        let telemetry_queue = self.telemetry.queue_len().await.map_err(domain_to_status)?;
        Ok((
            crashes.iter().filter(|c| c.state == PendingState::Queued).count() as u64,
            sessions.iter().filter(|s| s.state == PendingState::Queued).count() as u64,
            telemetry_queue as u64,
        ))
    }
}

fn state_str(state: PendingState) -> &'static str {
    match state {
        PendingState::Queued => "queued",
        PendingState::Delivered => "delivered",
        PendingState::Dropped => "dropped",
    }
}

#[tonic::async_trait]
impl DiagnosticsService for DiagnosticsServiceImpl {
    async fn list_pending_crashes(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<PendingCrashesResponse>, Status> {
        let crashes = self.queues.list_crashes().await.map_err(domain_to_status)?;
        let out = crashes
            .into_iter()
            .filter(|c| c.state == PendingState::Queued)
            .map(|c| PendingCrashInfo {
                crash_id: c.crash_id,
                fingerprint: c.fingerprint,
                state: state_str(c.state).to_string(),
                attempts: c.attempts,
                created_at_ms: c.created_at_ms,
            })
            .collect();
        Ok(Response::new(PendingCrashesResponse { crashes: out }))
    }

    async fn retry_pending(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<DrainReportInfo>, Status> {
        let report = crate::diagnostics::drain_all(
            self.queues.as_ref(),
            self.collector.as_ref(),
            self.telemetry.as_ref(),
        )
        .await
        .map_err(domain_to_status)?;
        Ok(Response::new(DrainReportInfo {
            sent: report.crashes_sent + report.sessions_sent + report.telemetry_sent,
            dropped: report.dropped,
        }))
    }

    async fn get_crash_analysis_history(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<CrashHistoryResponse>, Status> {
        let records = self
            .collector
            .crash_analysis_history()
            .await
            .map_err(domain_to_status)?;
        Ok(Response::new(CrashHistoryResponse {
            entries: records
                .into_iter()
                .map(|r| crate::proto::CrashAnalysisInfo {
                    crash_id: r.crash_id,
                    status: r.status,
                    text: r.text,
                })
                .collect(),
        }))
    }

    async fn get_support_bundle_info(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<SupportBundleInfo>, Status> {
        let (pending_crashes, pending_sessions, telemetry_queue) =
            self.counts().await?;
        Ok(Response::new(SupportBundleInfo {
            core_log_path: self.paths.core_log().display().to_string(),
            data_dir: self.paths.root.display().to_string(),
            pending_crashes,
            pending_sessions,
            telemetry_queue,
        }))
    }

    async fn get_diagnostics_snapshot(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<DiagnosticsSnapshot>, Status> {
        let (pending_crashes, pending_sessions, telemetry_queue) =
            self.counts().await?;
        let degraded_secret_events = if self.secret_store.strength() == SecretStoreStrength::DegradedFile {
            1
        } else {
            0
        };
        Ok(Response::new(DiagnosticsSnapshot {
            pending_crashes,
            pending_sessions,
            telemetry_queue,
            degraded_secret_events,
            server_status: Some(self.server_status().await),
        }))
    }
}
