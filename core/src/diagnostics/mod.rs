//! Diagnostics: сборщик крашей, drain очередей, восстановление сессий.
//! Uplink выбирается режимом (решение владельца №16): Legacy — реальный
//! Admin/auth API (`POST /api/report-crash`, `POST /api/stats/session`),
//! New — целевое API (`POST /crashes`, `POST /sessions`) по образцу плана.

pub mod bundle;
pub mod queue;
pub mod telemetry;

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::backend::{classify_http_status, BackendClient};
use crate::diagnostics::bundle::{build_crash_bundle, crash_fingerprint, CrashArtifacts};
use crate::diagnostics::queue::{PendingCrash, PendingKind, PendingQueues, PendingSession, PendingState, PENDING_MAX_ATTEMPTS};
use crate::diagnostics::telemetry::{retry_backoff_ms, TelemetryUploader};
use crate::error::{DomainError, ErrorKind, Result};
use crate::logs::{LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain};
use crate::minecraft::crash_detect::{classify_exit, ExitInput, LaunchOutcome};
use crate::minecraft::process_guard::RecoveredSession;
use crate::modpack::manifest::ManifestTokenSource;
use crate::paths::DataPaths;
use crate::ports::clock::{Clock, SystemClock};
use crate::ports::file_system::FileSystem;
use crate::ports::http::HttpRequest;
use crate::ports::secret::SecretStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticsMode {
    Legacy,
    New,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrainReport {
    pub crashes_sent: u64,
    pub sessions_sent: u64,
    pub telemetry_sent: u64,
    pub dropped: u64,
}

pub struct Uplink {
    pub backend: Arc<BackendClient>,
    pub base_url: String,
    pub mode: DiagnosticsMode,
    pub token_source: Arc<dyn ManifestTokenSource>,
}

pub struct CrashCollector {
    queues: Arc<PendingQueues>,
    fs: Arc<dyn FileSystem>,
    paths: DataPaths,
    telemetry: Arc<TelemetryUploader>,
    clock: Arc<dyn Clock>,
    logs: Option<Arc<LogHub>>,
    uplink: Option<Uplink>,
    #[cfg(test)]
    fail_before_mark: Arc<AtomicBool>,
}

impl CrashCollector {
    pub fn new(
        queues: Arc<PendingQueues>,
        fs: Arc<dyn FileSystem>,
        paths: DataPaths,
        telemetry: Arc<TelemetryUploader>,
    ) -> Self {
        Self {
            queues,
            fs,
            paths,
            telemetry,
            clock: Arc::new(SystemClock),
            logs: None,
            uplink: None,
            #[cfg(test)]
            fail_before_mark: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_logs(mut self, hub: Arc<LogHub>) -> Self {
        self.logs = Some(hub);
        self
    }

    pub fn with_uplink(
        mut self,
        backend: Arc<BackendClient>,
        base_url: String,
        mode: DiagnosticsMode,
        token_source: Arc<dyn ManifestTokenSource>,
    ) -> Self {
        self.uplink = Some(Uplink { backend, base_url, mode, token_source });
        self
    }

    pub fn queues(&self) -> &Arc<PendingQueues> {
        &self.queues
    }

    pub fn telemetry(&self) -> &Arc<TelemetryUploader> {
        &self.telemetry
    }

    #[cfg(test)]
    pub fn set_fail_before_mark(&self, value: bool) {
        self.fail_before_mark.store(value, Ordering::SeqCst);
    }

    async fn test_kill_point(&self) -> Result<()> {
        #[cfg(test)]
        if self.fail_before_mark.load(Ordering::SeqCst) {
            return Err(DomainError::new(ErrorKind::Unspecified, "test.kill_before_mark", false));
        }
        Ok(())
    }

    fn log(&self, level: LogLevelDomain, message: String) {
        if let Some(hub) = &self.logs {
            hub.record(LogRecordInput {
                level,
                source: LogSourceDomain::Core,
                target: "stardust::diagnostics".to_string(),
                message,
                operation_id: None,
                instance_key: None,
                session_id: None,
            });
        }
    }

    pub async fn maybe_collect(
        &self,
        session_id: &str,
        instance_key: &crate::paths::InstanceKey,
        exit: &ExitInput,
        mut artifacts: CrashArtifacts,
    ) -> Result<Option<PendingCrash>> {
        match classify_exit(exit) {
            LaunchOutcome::Normal => Ok(None),
            LaunchOutcome::Crashed { reason } => {
                artifacts.env.exit_code = exit.exit_code;
                let fingerprint = crash_fingerprint(&artifacts.latest_log_tail, &artifacts.env.mods);
                let created_at_ms = self.clock.now_ms();
                let short = &fingerprint[..fingerprint.len().min(12)];
                let crash_id = format!("crash-{session_id}-{short}");
                let bundle_path = self
                    .paths
                    .diagnostics_dir()
                    .join("crashes")
                    .join(format!("{crash_id}.zip"));
                let base_record = PendingCrash {
                    crash_id: crash_id.clone(),
                    fingerprint: fingerprint.clone(),
                    instance_key: instance_key.to_string(),
                    created_at_ms,
                    attempts: 0,
                    next_retry_at_ms: created_at_ms,
                    state: PendingState::Queued,
                    bundle_path: bundle_path.clone(),
                    server_id: artifacts.env.server_id.clone(),
                };
                match build_crash_bundle(self.fs.clone(), &artifacts, &bundle_path).await {
                    Ok(()) => {
                        self.queues.enqueue_crash(base_record.clone()).await?;
                        self.log(
                            LogLevelDomain::Warn,
                            format!("crash collected: {crash_id} ({reason})"),
                        );
                        Ok(Some(base_record))
                    }
                    Err(err) if err.code == "diagnostics.bundle_too_large" => {
                        let mut dropped = base_record;
                        dropped.state = PendingState::Dropped;
                        dropped.attempts = PENDING_MAX_ATTEMPTS;
                        self.queues.enqueue_crash(dropped.clone()).await?;
                        self.log(
                            LogLevelDomain::Warn,
                            format!("crash bundle too large, marked dropped: {crash_id}"),
                        );
                        Ok(Some(dropped))
                    }
                    Err(err) => Err(err),
                }
            }
        }
    }

    fn uplink(&self) -> Result<&Uplink> {
        self.uplink.as_ref().ok_or_else(|| {
            DomainError::new(ErrorKind::Unspecified, "diagnostics.uplink_unconfigured", false)
        })
    }

    async fn uplink_token(&self, uplink: &Uplink) -> Result<String> {
        match uplink.token_source.launcher_token().await? {
            Some(token) => Ok(token),
            None => Err(DomainError::new(ErrorKind::Unauthorized, "diagnostics.no_token", false)),
        }
    }

    async fn execute_status(
        backend: &BackendClient,
        req: HttpRequest,
    ) -> Result<()> {
        let resp = backend.execute(req).await?;
        let status = resp.status;
        let headers = resp.headers.clone();
        let _ = crate::ports::http::collect_limited(resp, 1024 * 1024).await;
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(classify_http_status(status, &headers))
        }
    }

    fn is_permanent(err: &DomainError) -> bool {
        matches!(
            err.kind,
            ErrorKind::InvalidInput
                | ErrorKind::NotFound
                | ErrorKind::PermissionDenied
                | ErrorKind::IntegrityMismatch
        )
    }

    async fn upload_crash_new(
        uplink: &Uplink,
        crash: &PendingCrash,
        token: &str,
        bundle_bytes: Vec<u8>,
    ) -> Result<()> {
        let body = bytes::Bytes::from(bundle_bytes);
        let req = HttpRequest {
            method: "POST".to_string(),
            url: format!("{}/crashes", uplink.base_url.trim_end_matches('/')),
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("x-server-id".to_string(), crash.server_id.clone()),
                ("x-fingerprint".to_string(), crash.fingerprint.clone()),
                ("x-crash-id".to_string(), crash.crash_id.clone()),
                ("content-type".to_string(), "application/zip".to_string()),
            ],
            body: Some(Box::pin(futures_util::stream::once(async move { Ok(body) }))),
        };
        Self::execute_status(&uplink.backend, req).await
    }

    async fn upload_crash_legacy(
        &self,
        uplink: &Uplink,
        crash: &PendingCrash,
        token: &str,
    ) -> Result<()> {
        use std::io::Read as _;
        let zip_bytes = self.fs.read(&crash.bundle_path).await?;
        let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|_| {
            DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_bundle_zip", false)
        })?;
        let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_bundle_zip", false)
            })?;
            let name = entry.name().to_string();
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_bundle_zip", false)
            })?;
            entries.insert(name, buf);
        }
        let text_of = |name: &str| -> String {
            entries
                .get(name)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default()
        };
        let env: serde_json::Value = entries
            .get("env.json")
            .and_then(|b| serde_json::from_slice(b).ok())
            .unwrap_or(serde_json::Value::Null);
        let crash_report = entries
            .iter()
            .filter(|(name, _)| name.starts_with("crash-reports/"))
            .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
            .next();
        let jvm_log = entries
            .iter()
            .filter(|(name, _)| name.starts_with("hs_err/"))
            .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        let manifest_sha = env
            .get("manifest_cache_blake3")
            .and_then(|v| v.as_str())
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        let player_choices: Vec<String> = env
            .get("choices")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let pair = item.as_array()?;
                        let name = pair.first()?.as_str()?;
                        let on = pair.get(1)?.as_bool().unwrap_or(false);
                        Some(format!("{name}: {}", if on { "on" } else { "off" }))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let body = serde_json::json!({
            "exitCode": env.get("exit_code"),
            "log": text_of("latest.log"),
            "crashReport": crash_report,
            "debugLog": entries.get("debug.log").map(|b| String::from_utf8_lossy(b).into_owned()),
            "jvmLog": if jvm_log.is_empty() { serde_json::Value::Null } else { serde_json::json!(jvm_log) },
            "launcherVersion": crate::CORE_VERSION,
            "manifestSha": manifest_sha,
            "playerChoices": player_choices,
            "environment": env,
            "mods": env.get("mods"),
        });
        let bytes = bytes::Bytes::from(serde_json::to_vec(&body).expect("тело сериализуется"));
        let req = HttpRequest {
            method: "POST".to_string(),
            url: format!("{}/api/report-crash", uplink.base_url.trim_end_matches('/')),
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("content-type".to_string(), "application/json".to_string()),
            ],
            body: Some(Box::pin(futures_util::stream::once(async move { Ok(bytes) }))),
        };
        Self::execute_status(&uplink.backend, req).await
    }

    pub async fn drain_crashes(&self) -> Result<DrainReport> {
        let uplink = self.uplink()?;
        let token = self.uplink_token(uplink).await?;
        let mut report = DrainReport::default();
        for crash in self.queues.list_crashes().await? {
            if crash.state != PendingState::Queued {
                continue;
            }
            if crash.next_retry_at_ms > self.clock.now_ms() {
                continue;
            }
            let upload = match uplink.mode {
                DiagnosticsMode::New => {
                    let bytes = self.fs.read(&crash.bundle_path).await;
                    match bytes {
                        Ok(bytes) => Self::upload_crash_new(uplink, &crash, &token, bytes).await,
                        Err(err) => Err(err),
                    }
                }
                DiagnosticsMode::Legacy => self.upload_crash_legacy(uplink, &crash, &token).await,
            };
            match upload {
                Ok(()) => {
                    self.test_kill_point().await?;
                    self.queues.mark_delivered_crash(&crash.crash_id).await?;
                    report.crashes_sent += 1;
                }
                Err(err) if Self::is_permanent(&err) => {
                    self.queues.set_crash_state(&crash.crash_id, PendingState::Dropped).await?;
                    report.dropped += 1;
                    self.log(
                        LogLevelDomain::Warn,
                        format!("crash permanently rejected {}: {}", crash.crash_id, err.code),
                    );
                }
                Err(err) => {
                    let next_retry = self.clock.now_ms() + retry_backoff_ms(crash.attempts);
                    let state = self
                        .queues
                        .record_attempt(PendingKind::Crash, &crash.crash_id, next_retry)
                        .await?;
                    if state == PendingState::Dropped {
                        report.dropped += 1;
                    }
                    self.log(
                        LogLevelDomain::Warn,
                        format!("crash upload retryable failure {}: {}", crash.crash_id, err.code),
                    );
                }
            }
        }
        Ok(report)
    }

    pub async fn drain_sessions(&self) -> Result<DrainReport> {
        let uplink = self.uplink()?;
        let token = self.uplink_token(uplink).await?;
        let mut report = DrainReport::default();
        for session in self.queues.list_sessions().await? {
            if session.state != PendingState::Queued {
                continue;
            }
            let upload = match uplink.mode {
                DiagnosticsMode::Legacy => {
                    let launched_ms = session.ended_at_ms - (session.duration_s as i64) * 1000;
                    let body = serde_json::json!({
                        "durationSeconds": session.duration_s,
                        "launchedAt": iso8601_ms(launched_ms),
                    });
                    let bytes = bytes::Bytes::from(serde_json::to_vec(&body).expect("тело сериализуется"));
                    Self::execute_status(
                        &uplink.backend,
                        HttpRequest {
                            method: "POST".to_string(),
                            url: format!("{}/api/stats/session", uplink.base_url.trim_end_matches('/')),
                            headers: vec![
                                ("authorization".to_string(), format!("Bearer {token}")),
                                ("content-type".to_string(), "application/json".to_string()),
                            ],
                            body: Some(Box::pin(futures_util::stream::once(async move { Ok(bytes) }))),
                        },
                    )
                    .await
                }
                DiagnosticsMode::New => {
                    let body = serde_json::json!({
                        "session_id": session.session_id,
                        "profile_id": session.profile_id,
                        "duration_s": session.duration_s,
                        "ended_at_ms": session.ended_at_ms,
                        "server_id": session.server_id,
                    });
                    let bytes = bytes::Bytes::from(serde_json::to_vec(&body).expect("тело сериализуется"));
                    Self::execute_status(
                        &uplink.backend,
                        HttpRequest {
                            method: "POST".to_string(),
                            url: format!("{}/sessions", uplink.base_url.trim_end_matches('/')),
                            headers: vec![
                                ("authorization".to_string(), format!("Bearer {token}")),
                                ("content-type".to_string(), "application/json".to_string()),
                            ],
                            body: Some(Box::pin(futures_util::stream::once(async move { Ok(bytes) }))),
                        },
                    )
                    .await
                }
            };
            match upload {
                Ok(()) => {
                    self.test_kill_point().await?;
                    self.queues.mark_delivered_session(&session.session_id).await?;
                    report.sessions_sent += 1;
                }
                Err(err) if Self::is_permanent(&err) => {
                    self.queues.set_session_state(&session.session_id, PendingState::Dropped).await?;
                    report.dropped += 1;
                }
                Err(err) => {
                    let next_retry = self.clock.now_ms() + retry_backoff_ms(session.attempts);
                    let state = self
                        .queues
                        .record_attempt(PendingKind::Session, &session.session_id, next_retry)
                        .await?;
                    if state == PendingState::Dropped {
                        report.dropped += 1;
                    }
                    let _ = err;
                }
            }
        }
        Ok(report)
    }

    /// История AI-анализа крашей: Legacy — `GET /api/crash-history` (свои по
    /// аккаунту), New — `GET /crashes/analysis` с фильтром по своим crash_id.
    pub async fn crash_analysis_history(&self) -> Result<Vec<CrashAnalysisRecord>> {
        let uplink = self.uplink()?;
        let token = self.uplink_token(uplink).await?;
        match uplink.mode {
            DiagnosticsMode::Legacy => {
                let resp = uplink
                    .backend
                    .execute(HttpRequest {
                        method: "GET".to_string(),
                        url: format!("{}/api/crash-history", uplink.base_url.trim_end_matches('/')),
                        headers: vec![("authorization".to_string(), format!("Bearer {token}"))],
                        body: None,
                    })
                    .await?;
                let status = resp.status;
                let headers = resp.headers.clone();
                let bytes = crate::ports::http::collect_limited(resp, 1024 * 1024).await?;
                if !(200..300).contains(&status) {
                    return Err(classify_http_status(status, &headers));
                }
                let entries: Vec<serde_json::Value> = serde_json::from_slice(&bytes)
                    .map_err(|_| DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_history", false))?;
                Ok(entries
                    .iter()
                    .filter(|e| e.get("eventType").and_then(|v| v.as_str()) == Some("client_crash"))
                    .map(|e| CrashAnalysisRecord {
                        crash_id: e.get("id").map(|v| v.to_string()).unwrap_or_default(),
                        status: e
                            .get("aiStatus")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string(),
                        text: match e.get("aiAnalysis") {
                            Some(serde_json::Value::String(s)) => s.clone(),
                            Some(other) => other.to_string(),
                            None => String::new(),
                        },
                    })
                    .collect())
            }
            DiagnosticsMode::New => {
                let own_ids: std::collections::HashSet<String> = self
                    .queues
                    .list_crashes()
                    .await?
                    .iter()
                    .map(|c| c.crash_id.clone())
                    .collect();
                let bytes = {
                    let resp = uplink
                        .backend
                        .execute(HttpRequest {
                            method: "GET".to_string(),
                            url: format!("{}/crashes/analysis", uplink.base_url.trim_end_matches('/')),
                            headers: vec![("authorization".to_string(), format!("Bearer {token}"))],
                            body: None,
                        })
                        .await?;
                    let status = resp.status;
                    let headers = resp.headers.clone();
                    let bytes = crate::ports::http::collect_limited(resp, 1024 * 1024).await?;
                    if !(200..300).contains(&status) {
                        return Err(classify_http_status(status, &headers));
                    }
                    bytes
                };
                #[derive(serde::Deserialize)]
                struct Wire { crash_id: String, status: String, #[serde(default)] text: String }
                let wire: Vec<Wire> = serde_json::from_slice(&bytes)
                    .map_err(|_| DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_history", false))?;
                Ok(wire
                    .into_iter()
                    .filter(|w| own_ids.contains(&w.crash_id))
                    .map(|w| CrashAnalysisRecord { crash_id: w.crash_id, status: w.status, text: w.text })
                    .collect())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashAnalysisRecord {
    pub crash_id: String,
    pub status: String,
    pub text: String,
}

pub async fn drain_all(
    _queues: &PendingQueues,
    collector: &CrashCollector,
    telemetry: &TelemetryUploader,
) -> Result<DrainReport> {
    let crashes = collector.drain_crashes().await?;
    let sessions = collector.drain_sessions().await?;
    let telemetry_sent = telemetry.drain().await?;
    Ok(DrainReport {
        crashes_sent: crashes.crashes_sent,
        sessions_sent: sessions.sessions_sent,
        telemetry_sent,
        dropped: crashes.dropped + sessions.dropped,
    })
}

/// Восстановление сессии без токена: запись создаётся даже с `profile_id=None`
/// (duration — по heartbeat'ам guard'а, не по факту смерти ядра).
pub async fn recover_session_to_pending(
    guard_recovered: RecoveredSession,
    queues: &PendingQueues,
    secret: &dyn SecretStore,
) -> Result<PendingSession> {
    let profile_id = match secret.get("session:current").await {
        Ok(Some(raw)) => serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|v| v.get("profile_id").and_then(|p| p.as_str()).map(|s| s.to_string())),
        _ => None,
    };
    let duration_s = ((guard_recovered.last_heartbeat_ms - guard_recovered.launched_at_ms) / 1000)
        .max(0) as u64;
    let server_id = crate::modpack::executor::parse_instance_key_string(
        &guard_recovered.instance_key,
    )
    .map(|k| k.server_id)
    .unwrap_or_default();
    let session = PendingSession {
        session_id: guard_recovered.session_id.clone(),
        profile_id,
        instance_key: guard_recovered.instance_key.clone(),
        server_id,
        duration_s,
        ended_at_ms: guard_recovered.last_heartbeat_ms,
        attempts: 0,
        state: PendingState::Queued,
    };
    queues.enqueue_session(session.clone()).await?;
    Ok(session)
}

fn iso8601_ms(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let (hour, minute, second) = (rem / 3_600_000, (rem % 3_600_000) / 60_000, (rem % 60_000) / 1000);
    // civil_from_days (Howard Hinnant)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::diagnostics::bundle::{BundleEnv, CrashArtifacts};
    use crate::diagnostics::queue::{PendingCrash, PendingSession};
    use crate::minecraft::crash_detect::ExitInput;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, InMemoryLocalStore, InMemorySecretStore};
    use crate::ports::secret::SecretStore as _;
    use std::path::PathBuf;

    struct StubToken;
    #[async_trait::async_trait]
    impl crate::modpack::manifest::ManifestTokenSource for StubToken {
        async fn launcher_token(&self) -> Result<Option<String>> {
            Ok(Some("tok".to_string()))
        }
    }

    fn harness(fake: FakeHttpClient, fs: Arc<FakeFileSystem>) -> (CrashCollector, Arc<PendingQueues>, Arc<ManualClock>) {
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec!["127.0.0.1".to_string()],
                allow_private_dev: true,
            },
            Arc::new(FakeDnsResolver::new()),
        ));
        let queues = Arc::new(PendingQueues::new(Arc::new(InMemoryLocalStore::new())));
        let clock = Arc::new(ManualClock::new(1_000_000));
        let telemetry = Arc::new(TelemetryUploader::with_uplink(
            Arc::new(InMemoryLocalStore::new()),
            backend.clone(),
            clock.clone(),
            "http://127.0.0.1:8080".to_string(),
            crate::diagnostics::telemetry::TelemetryMode::New,
        ));
        let collector = CrashCollector::new(
            queues.clone(),
            fs,
            DataPaths::new(PathBuf::from("data")),
            telemetry,
        )
        .with_clock(clock.clone())
        .with_uplink(
            backend,
            "http://127.0.0.1:8080".to_string(),
            DiagnosticsMode::New,
            Arc::new(StubToken),
        );
        (collector, queues, clock)
    }

    fn crash_record(id: &str, bundle: &str) -> PendingCrash {
        PendingCrash {
            crash_id: id.to_string(),
            fingerprint: "fp1".to_string(),
            instance_key: "srv1/b1/fabric".to_string(),
            created_at_ms: 1_000_000,
            attempts: 0,
            next_retry_at_ms: 0,
            state: PendingState::Queued,
            bundle_path: PathBuf::from(bundle),
            server_id: "srv1".to_string(),
        }
    }

    #[tokio::test]
    async fn kill_mid_drain_delivers_exactly_once_after_mark() {
        let fake = FakeHttpClient::new();
        fake.add_route_sequence(
            "POST",
            "http://127.0.0.1:8080/crashes",
            vec![
                (200, vec![], vec![b"ok".to_vec()]),
                (200, vec![], vec![b"ok".to_vec()]),
            ],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let (collector, queues, _clock) = harness(fake.clone(), fs.clone());
        fs.seed_file(PathBuf::from("data/diagnostics/crashes/c1.zip"), b"zip-bytes".to_vec());
        queues.enqueue_crash(crash_record("c1", "data/diagnostics/crashes/c1.zip")).await.unwrap();

        collector.set_fail_before_mark(true);
        let err = collector.drain_crashes().await.unwrap_err();
        assert_eq!(err.code, "test.kill_before_mark");
        assert_eq!(fake.requests().len(), 1, "сервер принял краш до kill");
        assert_eq!(queues.list_crashes().await.unwrap()[0].state, PendingState::Queued);

        collector.set_fail_before_mark(false);
        let report = collector.drain_crashes().await.unwrap();
        assert_eq!(report.crashes_sent, 1);
        let ids: Vec<String> = fake
            .requests()
            .iter()
            .filter(|r| r.url.ends_with("/crashes"))
            .filter_map(|r| {
                r.headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("x-crash-id"))
                    .map(|(_, v)| v.clone())
            })
            .collect();
        assert_eq!(ids, vec!["c1".to_string(), "c1".to_string()], "тот же crash_id при повторной доставке");
        assert_eq!(queues.list_crashes().await.unwrap()[0].state, PendingState::Delivered);

        let third = collector.drain_crashes().await.unwrap();
        assert_eq!(third.crashes_sent, 0);
        assert_eq!(
            fake.requests().iter().filter(|r| r.url.ends_with("/crashes")).count(),
            2,
            "третий drain ничего не шлёт"
        );
    }

    #[tokio::test]
    async fn kill_mid_session_drain_redelivers_same_session() {
        let fake = FakeHttpClient::new();
        fake.add_route_sequence(
            "POST",
            "http://127.0.0.1:8080/sessions",
            vec![
                (200, vec![], vec![b"ok".to_vec()]),
                (200, vec![], vec![b"ok".to_vec()]),
            ],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let (collector, queues, _clock) = harness(fake.clone(), fs);
        queues
            .enqueue_session(PendingSession {
                session_id: "sess-1".to_string(),
                profile_id: None,
                instance_key: "srv1/b1/fabric".to_string(),
                server_id: "srv1".to_string(),
                duration_s: 60,
                ended_at_ms: 2_000_000,
                attempts: 0,
                state: PendingState::Queued,
            })
            .await
            .unwrap();
        collector.set_fail_before_mark(true);
        assert!(collector.drain_sessions().await.is_err());
        collector.set_fail_before_mark(false);
        let report = collector.drain_sessions().await.unwrap();
        assert_eq!(report.sessions_sent, 1);
        let count = fake.requests().iter().filter(|r| r.url.ends_with("/sessions")).count();
        assert_eq!(count, 2);
        let bodies: Vec<String> = fake
            .requests()
            .iter()
            .filter(|r| r.url.ends_with("/sessions"))
            .map(|r| String::from_utf8_lossy(&r.body).into_owned())
            .collect();
        assert!(bodies.iter().all(|b| b.contains("sess-1")), "{bodies:?}");
        assert_eq!(collector.drain_sessions().await.unwrap().sessions_sent, 0);
    }

    #[tokio::test]
    async fn recovery_without_token_queues_pending_session() {
        let queues = PendingQueues::new(Arc::new(InMemoryLocalStore::new()));
        let secret = InMemorySecretStore::default();
        let recovered = RecoveredSession {
            session_id: "sess-9".to_string(),
            instance_key: "srv1/b1/fabric".to_string(),
            pid: 4242,
            launched_at_ms: 120_000,
            last_heartbeat_ms: 840_000,
        };
        let pending = recover_session_to_pending(recovered, &queues, &secret).await.unwrap();
        assert_eq!(pending.profile_id, None);
        assert!((718..=722).contains(&pending.duration_s), "duration={}", pending.duration_s);
        assert_eq!(pending.server_id, "srv1");

        // После «логина» drain отправляет её ровно один раз.
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/sessions",
            200,
            vec![],
            vec![b"ok".to_vec()],
        );
        let fs = Arc::new(FakeFileSystem::new());
        let (collector, queues2, _clock) = harness(fake.clone(), fs);
        // Переносим запись в очереди коллектора тем же стором нельзя (разные
        // инстансы) — вместо этого проверяем drain на тех же очередях через
        // новый collector с теми же queues.
        let _ = queues2;
        let collector2 = CrashCollector::new(
            Arc::new(queues.clone()),
            Arc::new(FakeFileSystem::new()),
            DataPaths::new(PathBuf::from("data")),
            Arc::new(TelemetryUploader::new(
                Arc::new(InMemoryLocalStore::new()),
                Arc::new(BackendClient::new(
                    Arc::new(fake.clone()),
                    AllowlistPolicy { allowed_hosts: vec!["127.0.0.1".to_string()], allow_private_dev: true },
                    Arc::new(FakeDnsResolver::new()),
                )),
                Arc::new(ManualClock::new(0)),
            )),
        )
        .with_uplink(
            Arc::new(BackendClient::new(
                Arc::new(fake.clone()),
                AllowlistPolicy { allowed_hosts: vec!["127.0.0.1".to_string()], allow_private_dev: true },
                Arc::new(FakeDnsResolver::new()),
            )),
            "http://127.0.0.1:8080".to_string(),
            DiagnosticsMode::New,
            Arc::new(StubToken),
        );
        let _ = collector;
        let report = collector2.drain_sessions().await.unwrap();
        assert_eq!(report.sessions_sent, 1);
        assert_eq!(collector2.drain_sessions().await.unwrap().sessions_sent, 0);
        assert_eq!(fake.requests().iter().filter(|r| r.url.ends_with("/sessions")).count(), 1);
    }

    #[tokio::test]
    async fn maybe_collect_drops_oversized_bundle() {
        let fs = Arc::new(FakeFileSystem::new());
        let (collector, queues, _clock) = harness(FakeHttpClient::new(), fs.clone());
        let big_report = PathBuf::from("instance/crash-reports/big.txt");
        fs.seed_file(&big_report, vec![b'x'; 7 * 1024 * 1024 + 1]);
        let artifacts = CrashArtifacts {
            latest_log_tail: b"SIGSEGV boom".to_vec(),
            crash_reports: vec![big_report],
            debug_log: None,
            hs_err: Vec::new(),
            env: BundleEnv {
                os: "macos".to_string(),
                java_version: "21".to_string(),
                mc_version: "1.21.1".to_string(),
                loader: "fabric".to_string(),
                mods: Vec::new(),
                choices: Vec::new(),
                manifest_cache_blake3: String::new(),
                server_id: "srv1".to_string(),
                exit_code: None,
            },
        };
        let exit = ExitInput {
            exit_code: Some(1),
            signal: Some(11),
            log_tail: vec!["SIGSEGV".to_string()],
            fresh_crash_report_mtime_ms: None,
            started_at_ms: 999_000,
        };
        let key = crate::paths::InstanceKey {
            server_id: "srv1".to_string(),
            build_key: "b1".to_string(),
            loader: "fabric".to_string(),
        };
        let record = collector
            .maybe_collect("sess-1", &key, &exit, artifacts)
            .await
            .unwrap()
            .expect("запись создана");
        assert_eq!(record.state, PendingState::Dropped);
        let listed = queues.list_crashes().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].state, PendingState::Dropped);
    }
}
