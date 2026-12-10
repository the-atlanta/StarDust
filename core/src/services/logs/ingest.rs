//! Ingest клиентских логов: валидация батча, редакция, капы, запись в LogHub.

use crate::error::{DomainError, ErrorKind, Result as DomainResult};
use crate::logs::{LogHub, LogLevelDomain, LogSourceDomain};
use crate::proto::ClientLogEntry;

pub const MAX_INGEST_BATCH: usize = 100;
const MAX_MESSAGE_BYTES: usize = 8 * 1024;
const MAX_TARGET_CHARS: usize = 128;

fn parse_level(text: &str) -> LogLevelDomain {
    match text.trim().to_ascii_lowercase().as_str() {
        "trace" => LogLevelDomain::Trace,
        "debug" => LogLevelDomain::Debug,
        "warn" | "warning" => LogLevelDomain::Warn,
        "error" => LogLevelDomain::Error,
        _ => LogLevelDomain::Info,
    }
}

fn parse_source(text: &str) -> LogSourceDomain {
    if text.trim().eq_ignore_ascii_case("protocol") {
        LogSourceDomain::Protocol
    } else {
        LogSourceDomain::Launcher
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

/// Общий ingest (live и demo): валидация батча, редакция секретов,
/// капы размера, запись в Hub. Возвращает санитизированные записи —
/// их live-путь дополнительно кладёт в telemetry-очередь на бэкенд.
pub fn ingest_into_hub(
    hub: &LogHub,
    entries: &[ClientLogEntry],
) -> DomainResult<(u64, u64, Vec<ClientLogEntry>)> {
    if entries.len() > MAX_INGEST_BATCH {
        return Err(DomainError::new(
            ErrorKind::InvalidInput,
            "logs.ingest_batch_too_large",
            false,
        ));
    }
    let mut redacted_count = 0u64;
    let mut sanitized = Vec::with_capacity(entries.len());
    for entry in entries {
        let redacted_text = crate::logs::redact(&entry.message);
        if redacted_text != entry.message {
            redacted_count += 1;
        }
        let message = truncate_bytes(&redacted_text, MAX_MESSAGE_BYTES);
        let target = if entry.target.trim().is_empty() {
            "client".to_string()
        } else {
            truncate_chars(entry.target.trim(), MAX_TARGET_CHARS)
        };
        hub.record(crate::logs::LogRecordInput {
            level: parse_level(&entry.level),
            source: parse_source(&entry.source),
            target: target.clone(),
            message: message.clone(),
            operation_id: None,
            instance_key: None,
            session_id: None,
        });
        sanitized.push(ClientLogEntry {
            timestamp_ms: entry.timestamp_ms,
            level: entry.level.clone(),
            source: entry.source.clone(),
            target,
            message,
        });
    }
    Ok((entries.len() as u64, redacted_count, sanitized))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::diagnostics::telemetry::{TelemetryMode, TelemetryUploader};
    use crate::logs::LogSourceDomain;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeFileSystem, FakeHttpClient, InMemoryLocalStore};
    use crate::ports::{Clock as _, FileSystem};
    use crate::logs::LogFilter as DomainLogFilter;
    use crate::proto::log_service_server::LogService as _;
    use crate::proto::IngestClientLogsRequest;
    use crate::services::logs::LogServiceImpl;
    use std::sync::Arc;
    use tonic::Request;

    #[tokio::test]
    async fn ingest_redacts_records_to_hub_and_enqueues_telemetry() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let hub = Arc::new(LogHub::new(
            Arc::new(ManualClock::new(0)),
            fs,
            std::path::PathBuf::from("logs/core.log"),
        ));
        let telemetry = Arc::new(TelemetryUploader::with_uplink(
            Arc::new(InMemoryLocalStore::new()),
            Arc::new(BackendClient::new(
                Arc::new(FakeHttpClient::new()),
                AllowlistPolicy { allowed_hosts: vec!["127.0.0.1".to_string()], allow_private_dev: true },
                Arc::new(crate::backend::SystemDnsResolver),
            )),
            Arc::new(ManualClock::new(0)),
            "http://127.0.0.1:8080".to_string(),
            TelemetryMode::Legacy,
        ));
        let service = LogServiceImpl::new(hub.clone(), Some(telemetry.clone()));
        let resp = service
            .ingest_client_logs(Request::new(IngestClientLogsRequest {
                launcher: "StardustMac/1.0".to_string(),
                entries: vec![
                    ClientLogEntry {
                        timestamp_ms: 111,
                        level: "info".to_string(),
                        source: "launcher".to_string(),
                        target: "ui".to_string(),
                        message: "hello token=supersecretvalue world".to_string(),
                    },
                    ClientLogEntry {
                        timestamp_ms: 112,
                        level: "error".to_string(),
                        source: "protocol".to_string(),
                        target: "net".to_string(),
                        message: "plain".to_string(),
                    },
                ],
            }))
            .await
            .expect("ingest")
            .into_inner();
        assert_eq!(resp.accepted, 2);
        assert_eq!(resp.redacted, 1, "секрет отредактирован в одной записи");
        assert_eq!(telemetry.queue_len().await.unwrap(), 1, "батч в telemetry-очереди");

        let compiled = DomainLogFilter { source: Some(LogSourceDomain::Launcher), ..Default::default() }.compile().unwrap();
        let visible = hub.snapshot(&compiled, 10);
        assert_eq!(visible.len(), 1);
        assert!(!visible[0].message.contains("supersecretvalue"), "секрет не должен лежать в Hub: {}", visible[0].message);
        assert!(visible[0].message.contains("[REDACTED]"), "редакция на месте: {}", visible[0].message);
    }

    #[tokio::test]
    async fn ingest_batch_cap_rejects_over_limit() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let hub = Arc::new(LogHub::new(Arc::new(ManualClock::new(0)), fs, std::path::PathBuf::from("logs/core.log")));
        let entries: Vec<ClientLogEntry> = (0..101)
            .map(|_| ClientLogEntry {
                timestamp_ms: 1,
                level: "info".to_string(),
                source: "launcher".to_string(),
                target: "t".to_string(),
                message: "m".to_string(),
            })
            .collect();
        let err = ingest_into_hub(&hub, &entries).unwrap_err();
        assert_eq!(err.code, "logs.ingest_batch_too_large");
    }
}
