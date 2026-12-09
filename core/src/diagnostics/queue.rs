//! Персистентные pending-очереди крашей и сессий в LocalStore.
//! Кап крашей: полная очередь не вытесняет недоставленные — ошибка вызова.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::local_store::LocalStore;

pub const PENDING_CRASH_CAP: usize = 10;
pub const PENDING_MAX_ATTEMPTS: u32 = 5;
pub const PENDING_BUNDLE_MAX_BYTES: u64 = 7 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PendingState {
    Queued,
    Delivered,
    Dropped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingCrash {
    pub crash_id: String,
    pub fingerprint: String,
    pub instance_key: String,
    pub created_at_ms: i64,
    pub attempts: u32,
    pub next_retry_at_ms: i64,
    pub state: PendingState,
    pub bundle_path: PathBuf,
    pub server_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSession {
    pub session_id: String,
    pub profile_id: Option<String>,
    pub instance_key: String,
    pub server_id: String,
    pub duration_s: u64,
    pub ended_at_ms: i64,
    pub attempts: u32,
    pub state: PendingState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingKind {
    Crash,
    Session,
}

const TABLE_CRASH: &str = "pending_crash";
const TABLE_SESSION: &str = "pending_session";

#[derive(Clone)]
pub struct PendingQueues {
    store: Arc<dyn LocalStore>,
}

fn corrupt() -> DomainError {
    DomainError::new(ErrorKind::CorruptState, "diagnostics.queue_corrupt", false)
}

impl PendingQueues {
    pub fn new(store: Arc<dyn LocalStore>) -> Self {
        Self { store }
    }

    pub async fn enqueue_crash(&self, crash: PendingCrash) -> Result<()> {
        let queued = self
            .list_crashes()
            .await?
            .iter()
            .filter(|c| c.state == PendingState::Queued)
            .count();
        if queued >= PENDING_CRASH_CAP {
            tracing::warn!(
                crash_id = %crash.crash_id,
                "pending crash queue full, новая запись не вытесняет недоставленные"
            );
            return Err(DomainError::new(
                ErrorKind::Busy,
                "diagnostics.crash_queue_full",
                false,
            ));
        }
        let bytes = serde_json::to_vec(&crash).expect("PendingCrash сериализуется");
        self.store.put(TABLE_CRASH, &crash.crash_id, &bytes).await
    }

    pub async fn enqueue_session(&self, session: PendingSession) -> Result<()> {
        let bytes = serde_json::to_vec(&session).expect("PendingSession сериализуется");
        self.store.put(TABLE_SESSION, &session.session_id, &bytes).await
    }

    pub async fn list_crashes(&self) -> Result<Vec<PendingCrash>> {
        let mut out = Vec::new();
        for key in self.store.list_keys(TABLE_CRASH, "").await? {
            if let Some(bytes) = self.store.get(TABLE_CRASH, &key).await? {
                out.push(serde_json::from_slice::<PendingCrash>(&bytes).map_err(|_| corrupt())?);
            }
        }
        out.sort_by(|a, b| {
            a.created_at_ms
                .cmp(&b.created_at_ms)
                .then_with(|| a.crash_id.cmp(&b.crash_id))
        });
        Ok(out)
    }

    pub async fn list_sessions(&self) -> Result<Vec<PendingSession>> {
        let mut out = Vec::new();
        for key in self.store.list_keys(TABLE_SESSION, "").await? {
            if let Some(bytes) = self.store.get(TABLE_SESSION, &key).await? {
                out.push(
                    serde_json::from_slice::<PendingSession>(&bytes).map_err(|_| corrupt())?,
                );
            }
        }
        out.sort_by(|a, b| {
            a.ended_at_ms
                .cmp(&b.ended_at_ms)
                .then_with(|| a.session_id.cmp(&b.session_id))
        });
        Ok(out)
    }

    pub async fn mark_delivered_crash(&self, crash_id: &str) -> Result<()> {
        self.set_crash_state(crash_id, PendingState::Delivered).await
    }

    pub async fn mark_delivered_session(&self, session_id: &str) -> Result<()> {
        self.set_session_state(session_id, PendingState::Delivered).await
    }

    pub async fn set_crash_state(&self, crash_id: &str, state: PendingState) -> Result<()> {
        let mut crash = self
            .get_crash(crash_id)
            .await?
            .ok_or_else(|| DomainError::new(ErrorKind::NotFound, "diagnostics.crash_not_found", false))?;
        crash.state = state;
        let bytes = serde_json::to_vec(&crash).expect("PendingCrash сериализуется");
        self.store.put(TABLE_CRASH, &crash.crash_id, &bytes).await
    }

    pub async fn set_session_state(&self, session_id: &str, state: PendingState) -> Result<()> {
        let mut session = self
            .get_session(session_id)
            .await?
            .ok_or_else(|| DomainError::new(ErrorKind::NotFound, "diagnostics.session_not_found", false))?;
        session.state = state;
        let bytes = serde_json::to_vec(&session).expect("PendingSession сериализуется");
        self.store.put(TABLE_SESSION, &session.session_id, &bytes).await
    }

    async fn get_crash(&self, crash_id: &str) -> Result<Option<PendingCrash>> {
        match self.store.get(TABLE_CRASH, crash_id).await? {
            Some(bytes) => Ok(Some(serde_json::from_slice(&bytes).map_err(|_| corrupt())?)),
            None => Ok(None),
        }
    }

    async fn get_session(&self, session_id: &str) -> Result<Option<PendingSession>> {
        match self.store.get(TABLE_SESSION, session_id).await? {
            Some(bytes) => Ok(Some(serde_json::from_slice(&bytes).map_err(|_| corrupt())?)),
            None => Ok(None),
        }
    }

    pub async fn record_attempt(
        &self,
        kind: PendingKind,
        id: &str,
        next_retry_at_ms: i64,
    ) -> Result<PendingState> {
        match kind {
            PendingKind::Crash => {
                let mut crash = self.get_crash(id).await?.ok_or_else(|| {
                    DomainError::new(ErrorKind::NotFound, "diagnostics.crash_not_found", false)
                })?;
                crash.attempts += 1;
                if crash.attempts >= PENDING_MAX_ATTEMPTS {
                    crash.state = PendingState::Dropped;
                } else {
                    crash.next_retry_at_ms = next_retry_at_ms;
                }
                let state = crash.state;
                let bytes = serde_json::to_vec(&crash).expect("PendingCrash сериализуется");
                self.store.put(TABLE_CRASH, &crash.crash_id, &bytes).await?;
                Ok(state)
            }
            PendingKind::Session => {
                let mut session = self.get_session(id).await?.ok_or_else(|| {
                    DomainError::new(ErrorKind::NotFound, "diagnostics.session_not_found", false)
                })?;
                session.attempts += 1;
                if session.attempts >= PENDING_MAX_ATTEMPTS {
                    session.state = PendingState::Dropped;
                }
                let state = session.state;
                let bytes = serde_json::to_vec(&session).expect("PendingSession сериализуется");
                self.store.put(TABLE_SESSION, &session.session_id, &bytes).await?;
                Ok(state)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::InMemoryLocalStore;

    fn crash(id: &str, created: i64) -> PendingCrash {
        PendingCrash {
            crash_id: id.to_string(),
            fingerprint: "fp".to_string(),
            instance_key: "s1/b1/fabric".to_string(),
            created_at_ms: created,
            attempts: 0,
            next_retry_at_ms: created,
            state: PendingState::Queued,
            bundle_path: PathBuf::from(format!("diagnostics/{id}.zip")),
            server_id: "s1".to_string(),
        }
    }

    #[tokio::test]
    async fn crash_cap_rejects_eleventh_without_eviction() {
        let queues = PendingQueues::new(Arc::new(InMemoryLocalStore::new()));
        for i in 0..PENDING_CRASH_CAP {
            queues.enqueue_crash(crash(&format!("c{i}"), i as i64)).await.unwrap();
        }
        let err = queues.enqueue_crash(crash("c10", 10)).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Busy);
        assert_eq!(err.code, "diagnostics.crash_queue_full");
        let listed = queues.list_crashes().await.unwrap();
        assert_eq!(listed.len(), PENDING_CRASH_CAP);
        assert!(listed.iter().all(|c| c.crash_id != "c10"), "11-й не вытесняет");

        // После доставки одного места хватает.
        queues.mark_delivered_crash("c0").await.unwrap();
        queues.enqueue_crash(crash("c10", 10)).await.unwrap();
    }

    #[tokio::test]
    async fn record_attempt_drops_at_cap() {
        let queues = PendingQueues::new(Arc::new(InMemoryLocalStore::new()));
        queues.enqueue_crash(crash("c1", 0)).await.unwrap();
        let mut state = PendingState::Queued;
        for attempt in 1..=PENDING_MAX_ATTEMPTS {
            state = queues
                .record_attempt(PendingKind::Crash, "c1", 1_000 * attempt as i64)
                .await
                .unwrap();
        }
        assert_eq!(state, PendingState::Dropped);
        let listed = queues.list_crashes().await.unwrap();
        assert_eq!(listed[0].attempts, PENDING_MAX_ATTEMPTS);
        assert_eq!(listed[0].state, PendingState::Dropped);
    }

    #[tokio::test]
    async fn queues_persist_across_instances_on_same_store() {
        let store: Arc<dyn LocalStore> = Arc::new(InMemoryLocalStore::new());
        let first = PendingQueues::new(store.clone());
        first.enqueue_crash(crash("c1", 5)).await.unwrap();
        first
            .enqueue_session(PendingSession {
                session_id: "sess-1".to_string(),
                profile_id: None,
                instance_key: "s1/b1/fabric".to_string(),
                server_id: "s1".to_string(),
                duration_s: 720,
                ended_at_ms: 10_000,
                attempts: 0,
                state: PendingState::Queued,
            })
            .await
            .unwrap();
        let second = PendingQueues::new(store);
        assert_eq!(second.list_crashes().await.unwrap().len(), 1);
        let sessions = second.list_sessions().await.unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].profile_id, None, "сессия без профиля пишется как есть");
    }
}
