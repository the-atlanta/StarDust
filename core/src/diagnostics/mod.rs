//! Diagnostics: сборщик крашей, drain очередей, восстановление сессий.
//! Uplink выбирается режимом (решение владельца №16): Legacy — реальный
//! Admin/auth API (`POST /api/report-crash`, `POST /api/stats/session`),
//! New — целевое API (`POST /crashes`, `POST /sessions`) по образцу плана.

pub mod bundle;
pub mod last_exit;
pub mod queue;
pub mod server_status;
pub mod swr;
pub mod ttl;
pub mod telemetry;

/// Клонирование со специализированным быстрым путём для `Copy`-типов.
pub(crate) trait CheapClone: Sized {
    fn cheap_clone(&self) -> Self;
}
impl<T: Clone> CheapClone for T {
    default fn cheap_clone(&self) -> Self {
        self.clone()
    }
}
impl<T: Copy> CheapClone for T {
    fn cheap_clone(&self) -> Self {
        *self
    }
}

#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::BTreeMap;
use std::io::Cursor;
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


mod collect_a;
mod collect_b;
pub mod history;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashAnalysisRecord {
    pub crash_id: String,
    pub status: String,
    pub text: String,
    /// Epoch ms записи; 0 — неизвестно.
    pub recorded_at_ms: i64,
    /// low|medium|high|critical от AI-сервера; пусто — разбора нет.
    pub severity: String,
    pub summary: String,
    /// "server" | "local".
    pub source: String,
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
mod tests;
