//! Локальная очередь телеметрии: seq монотонный через LocalStore::incr
//! (решение владельца №4: server_id везде), батчи ≤100, delivered только
//! после 2xx. Legacy-режим: клиентского эндпоинта у Admin API нет
//! (`/api/server/telemetry` — серверный heartbeat, не клиентские события) —
//! события дропаются с лог-предупреждением (честно, не тихо).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::backend::{classify_http_status, BackendClient};
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::clock::Clock;
use crate::ports::http::HttpRequest;
use crate::ports::local_store::LocalStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TelemetryMode {
    Legacy,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryEvent {
    pub server_id: String,
    pub seq: u64,
    pub ts_ms: i64,
    pub kind: String,
    pub payload_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredTelemetry {
    event: TelemetryEvent,
    attempts: u32,
    next_retry_at_ms: i64,
}

const TABLE: &str = "telemetry";
const BATCH_MAX: usize = 100;
const MAX_ATTEMPTS: u32 = 5;
pub const DEFAULT_TELEMETRY_BASE_URL: &str = "http://127.0.0.1:8080";

pub fn retry_backoff_ms(attempts: u32) -> i64 {
    const TABLE_MS: [i64; 4] = [60_000, 300_000, 900_000, 3_600_000];
    TABLE_MS[(attempts as usize).min(TABLE_MS.len() - 1)]
}

pub struct TelemetryUploader {
    store: Arc<dyn LocalStore>,
    backend: Arc<BackendClient>,
    clock: Arc<dyn Clock>,
    base_url: String,
    mode: TelemetryMode,
}

impl TelemetryUploader {
    pub fn new(store: Arc<dyn LocalStore>, backend: Arc<BackendClient>, clock: Arc<dyn Clock>) -> Self {
        Self::with_uplink(store, backend, clock, DEFAULT_TELEMETRY_BASE_URL.to_string(), TelemetryMode::New)
    }

    pub fn with_uplink(
        store: Arc<dyn LocalStore>,
        backend: Arc<BackendClient>,
        clock: Arc<dyn Clock>,
        base_url: String,
        mode: TelemetryMode,
    ) -> Self {
        Self { store, backend, clock, base_url, mode }
    }

    fn key_of(event: &TelemetryEvent) -> String {
        format!("{}:{:020}", event.server_id, event.seq)
    }

    pub async fn enqueue(
        &self,
        server_id: &str,
        kind: &str,
        payload: serde_json::Value,
    ) -> Result<u64> {
        let seq = self.store.incr("telemetry_seq", server_id).await?;
        let event = TelemetryEvent {
            server_id: server_id.to_string(),
            seq,
            ts_ms: self.clock.now_ms(),
            kind: kind.to_string(),
            payload_json: payload.to_string(),
        };
        let stored = StoredTelemetry {
            event,
            attempts: 0,
            next_retry_at_ms: 0,
        };
        let bytes = serde_json::to_vec(&stored).expect("StoredTelemetry сериализуется");
        self.store.put(TABLE, &Self::key_of(&stored.event), &bytes).await?;
        Ok(seq)
    }

    async fn load_all(&self) -> Result<Vec<StoredTelemetry>> {
        let mut out = Vec::new();
        for key in self.store.list_keys(TABLE, "").await? {
            if let Some(bytes) = self.store.get(TABLE, &key).await? {
                out.push(serde_json::from_slice::<StoredTelemetry>(&bytes).map_err(|_| {
                    DomainError::new(ErrorKind::CorruptState, "telemetry.corrupt", false)
                })?);
            }
        }
        out.sort_by(|a, b| {
            a.event
                .server_id
                .cmp(&b.event.server_id)
                .then_with(|| a.event.seq.cmp(&b.event.seq))
        });
        Ok(out)
    }

    pub async fn queue_len(&self) -> Result<usize> {
        Ok(self.load_all().await?.len())
    }

    async fn delete_stored(&self, stored: &StoredTelemetry) -> Result<()> {
        self.store.delete(TABLE, &Self::key_of(&stored.event)).await
    }

    async fn apply_retry(&self, batch: &[StoredTelemetry], now_ms: i64) -> Result<()> {
        for stored in batch {
            let mut updated = stored.clone();
            updated.attempts += 1;
            if updated.attempts >= MAX_ATTEMPTS {
                self.delete_stored(stored).await?;
                tracing::warn!(
                    server_id = %stored.event.server_id,
                    seq = stored.event.seq,
                    "telemetry event dropped after max attempts"
                );
                continue;
            }
            updated.next_retry_at_ms = now_ms + retry_backoff_ms(updated.attempts - 1);
            let bytes = serde_json::to_vec(&updated).expect("StoredTelemetry сериализуется");
            self.store.put(TABLE, &Self::key_of(&updated.event), &bytes).await?;
        }
        Ok(())
    }

    /// Отправляет накопленное батчами. Возвращает число доставленных.
    /// Legacy: клиентского эндпоинта нет — события дропаются с предупреждением.
    pub async fn drain(&self) -> Result<u64> {
        if self.mode == TelemetryMode::Legacy {
            let all = self.load_all().await?;
            if !all.is_empty() {
                tracing::warn!(
                    dropped = all.len(),
                    "legacy telemetry endpoint absent, dropping queued telemetry events"
                );
                for stored in &all {
                    self.delete_stored(stored).await?;
                }
            }
            return Ok(0);
        }
        let mut sent: u64 = 0;
        loop {
            let now = self.clock.now_ms();
            let batch: Vec<StoredTelemetry> = self
                .load_all()
                .await?
                .into_iter()
                .filter(|s| s.next_retry_at_ms <= now)
                .take(BATCH_MAX)
                .collect();
            if batch.is_empty() {
                return Ok(sent);
            }
            let events: Vec<&TelemetryEvent> = batch.iter().map(|s| &s.event).collect();
            let body = serde_json::json!({ "events": events });
            let bytes = bytes::Bytes::from(serde_json::to_vec(&body).expect("тело сериализуется"));
            let req = HttpRequest {
                method: "POST".to_string(),
                url: format!("{}/telemetry/events", self.base_url.trim_end_matches('/')),
                headers: vec![("content-type".to_string(), "application/json".to_string())],
                body: Some(Box::pin(futures_util::stream::once(async move { Ok(bytes) }))),
            };
            let resp = match self.backend.execute(req).await {
                Ok(resp) => resp,
                Err(err) => {
                    // Транспортная ошибка сети — retryable по классификации.
                    self.apply_retry(&batch, now).await?;
                    let _ = err;
                    return Ok(sent);
                }
            };
            let status = resp.status;
            let headers = resp.headers.clone();
            let _ = crate::ports::http::collect_limited(resp, 1024 * 1024).await;
            if (200..300).contains(&status) {
                for stored in &batch {
                    self.delete_stored(stored).await?;
                }
                sent += batch.len() as u64;
                continue;
            }
            let err = classify_http_status(status, &headers);
            let retryable = matches!(
                err.kind,
                ErrorKind::RateLimited | ErrorKind::NetworkTransient | ErrorKind::Unauthorized
            );
            if retryable {
                self.apply_retry(&batch, now).await?;
                return Ok(sent);
            }
            // Permanent 4xx: дроп батча с лог-событием, без вечного ретрая.
            tracing::warn!(
                status,
                code = %err.code,
                dropped = batch.len(),
                "telemetry batch permanently rejected, dropping"
            );
            for stored in &batch {
                self.delete_stored(stored).await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeHttpClient, InMemoryLocalStore};

    fn setup(fake: FakeHttpClient, mode: TelemetryMode) -> (TelemetryUploader, Arc<ManualClock>) {
        let resolver = FakeDnsResolver::new();
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec!["127.0.0.1".to_string()],
                allow_private_dev: true,
            },
            Arc::new(resolver),
        ));
        let clock = Arc::new(ManualClock::new(10_000));
        let uploader = TelemetryUploader::with_uplink(
            Arc::new(InMemoryLocalStore::new()),
            backend,
            clock.clone(),
            "http://127.0.0.1:8080".to_string(),
            mode,
        );
        (uploader, clock)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn parallel_enqueue_seq_unique_and_monotonic() {
        let (uploader, _clock) = setup(FakeHttpClient::new(), TelemetryMode::New);
        let uploader = Arc::new(uploader);
        let mut tasks = Vec::new();
        for i in 0..50 {
            let up = uploader.clone();
            tasks.push(tokio::spawn(async move {
                up.enqueue("srv1", "metric", serde_json::json!({"i": i})).await.unwrap()
            }));
        }
        let mut seqs = Vec::new();
        for task in tasks {
            seqs.push(task.await.unwrap());
        }
        seqs.sort_unstable();
        assert_eq!(seqs, (1..=50).collect::<Vec<u64>>(), "seq уникальны и без дырок 1..=50");
        assert_eq!(uploader.queue_len().await.unwrap(), 50);
    }

    #[tokio::test]
    async fn drain_retryable_500_then_succeeds_and_server_id_present() {
        let fake = FakeHttpClient::new();
        fake.add_route_sequence(
            "POST",
            "http://127.0.0.1:8080/telemetry/events",
            vec![
                (500, vec![], vec![b"boom".to_vec()]),
                (200, vec![], vec![br#"{"ok":true}"#.to_vec()]),
            ],
        );
        let (uploader, clock) = setup(fake.clone(), TelemetryMode::New);
        uploader.enqueue("srv1", "session", serde_json::json!({"duration_s": 5})).await.unwrap();
        uploader.enqueue("srv1", "metric", serde_json::json!({})).await.unwrap();

        let first = uploader.drain().await.unwrap();
        assert_eq!(first, 0, "500 — ничего не доставлено");
        assert_eq!(uploader.queue_len().await.unwrap(), 2, "retryable — события остаются");

        clock.advance_ms(61_000); // backoff 1m прошёл
        let second = uploader.drain().await.unwrap();
        assert_eq!(second, 2);
        assert_eq!(uploader.queue_len().await.unwrap(), 0);

        let bodies: Vec<String> = fake
            .requests()
            .iter()
            .filter(|r| r.url.contains("telemetry/events"))
            .map(|r| String::from_utf8_lossy(&r.body).into_owned())
            .collect();
        assert_eq!(bodies.len(), 2);
        assert!(bodies[1].contains("\"server_id\":\"srv1\""), "server_id в событии: {}", bodies[1]);
        assert!(bodies[1].contains("\"seq\":1"));
    }

    #[tokio::test]
    async fn drain_permanent_400_drops_without_retry_loop() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "POST",
            "http://127.0.0.1:8080/telemetry/events",
            400,
            vec![],
            vec![b"bad".to_vec()],
        );
        let (uploader, _clock) = setup(fake.clone(), TelemetryMode::New);
        uploader.enqueue("srv1", "metric", serde_json::json!({})).await.unwrap();
        let sent = uploader.drain().await.unwrap();
        assert_eq!(sent, 0);
        assert_eq!(uploader.queue_len().await.unwrap(), 0, "400 — permanent drop, не вечный retry");
        let count = fake.requests().len();
        let _ = uploader.drain().await.unwrap();
        assert_eq!(fake.requests().len(), count, "повторный drain ничего не шлёт");
    }

    #[tokio::test]
    async fn legacy_mode_drops_with_no_endpoint() {
        let fake = FakeHttpClient::new();
        let (uploader, _clock) = setup(fake.clone(), TelemetryMode::Legacy);
        uploader.enqueue("srv1", "metric", serde_json::json!({})).await.unwrap();
        assert_eq!(uploader.drain().await.unwrap(), 0);
        assert_eq!(uploader.queue_len().await.unwrap(), 0);
        assert!(fake.requests().is_empty(), "legacy не дёргает несуществующий эндпоинт");
    }
}
