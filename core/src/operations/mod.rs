//! Реестр долгих операций: `operation_id`, фазы, монотонный прогресс,
//! replay-снапшоты для `SubscribeOperation` (ring 256 событий на операцию).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::mpsc;

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::idgen::IdGen;

const RING_CAPACITY: usize = 256;
const CHANNEL_CAPACITY: usize = 256;

#[derive(Debug, Clone, PartialEq)]
pub struct OperationSnapshotDomain {
    pub operation_id: String,
    pub kind: String,
    pub state: String,
    pub phase: String,
    pub progress: f64,
    pub seq: u64,
    pub error: Option<DomainError>,
    pub warnings: Vec<String>,
    pub hint: Option<String>,
    /// Challenge сброса пароля для клиента (см. proto challenge_id).
    pub challenge_id: Option<String>,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub eta_secs: Option<i64>,
}

#[derive(Debug)]
struct OperationRecord {
    snapshot: OperationSnapshotDomain,
    events: VecDeque<OperationSnapshotDomain>,
    subscribers: Vec<mpsc::Sender<OperationSnapshotDomain>>,
    finished: bool,
    rate_ema_bps: Option<f64>,
    last_bytes_at: Option<Instant>,
}

impl OperationRecord {
    fn push_event(&mut self) {
        let snap = self.snapshot.clone();
        self.events.push_back(snap.clone());
        while self.events.len() > RING_CAPACITY {
            self.events.pop_front();
        }
        self.subscribers
            .retain(|tx| tx.try_send(snap.clone()).is_ok());
    }
}

pub struct OperationRegistry {
    idgen: Arc<dyn IdGen>,
    inner: Mutex<HashMap<String, OperationRecord>>,
}

impl OperationRegistry {
    pub fn new(idgen: Arc<dyn IdGen>) -> Self {
        Self {
            idgen,
            inner: Mutex::new(HashMap::new()),
        }
    }

    pub fn register(&self, kind: &str) -> String {
        let operation_id = self.idgen.uuid();
        let snapshot = OperationSnapshotDomain {
            operation_id: operation_id.clone(),
            kind: kind.to_string(),
            state: "running".to_string(),
            phase: String::new(),
            progress: 0.0,
            seq: 0,
            error: None,
            warnings: Vec::new(),
            hint: None,
            challenge_id: None,
            downloaded_bytes: None,
            total_bytes: None,
            eta_secs: None,
        };
        let mut record = OperationRecord {
            snapshot,
            events: VecDeque::new(),
            subscribers: Vec::new(),
            finished: false,
            rate_ema_bps: None,
            last_bytes_at: None,
        };
        record.events.push_back(record.snapshot.clone());
        self.inner
            .lock()
            .expect("OperationRegistry mutex отравлен")
            .insert(operation_id.clone(), record);
        operation_id
    }

    pub fn set_phase(&self, operation_id: &str, phase: &str, progress: f64) {
        self.set_progress(operation_id, phase, progress, None, None);
    }

    /// Прогресс с байтами: `downloaded`/`total` обновляют snapshot и
    /// оценку ETA (EMA скорости по выборкам внутри операции; пока
    /// выборок недостаточно — `eta_secs` остаётся `None`).
    pub fn set_progress(
        &self,
        operation_id: &str,
        phase: &str,
        progress: f64,
        downloaded: Option<u64>,
        total: Option<u64>,
    ) {
        let mut inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        if let Some(record) = inner.get_mut(operation_id) {
            if record.finished {
                return;
            }
            let clamped = progress.clamp(0.0, 1.0);
            record.snapshot.progress = clamped.max(record.snapshot.progress);
            record.snapshot.phase = phase.to_string();
            if let Some(total) = total {
                record.snapshot.total_bytes = Some(total);
            }
            if let Some(dl) = downloaded {
                let prev = record.snapshot.downloaded_bytes;
                let now = Instant::now();
                if let (Some(at), Some(prev_dl)) = (record.last_bytes_at, prev) {
                    let dt = now.duration_since(at).as_secs_f64();
                    if dt >= 0.05 && dl >= prev_dl {
                        let inst_rate = (dl - prev_dl) as f64 / dt;
                        record.rate_ema_bps = Some(match record.rate_ema_bps {
                            Some(rate) => 0.7 * rate + 0.3 * inst_rate,
                            None => inst_rate,
                        });
                    }
                }
                record.last_bytes_at = Some(now);
                record.snapshot.downloaded_bytes = Some(dl);
                record.snapshot.eta_secs = match (record.snapshot.total_bytes, record.rate_ema_bps) {
                    (Some(total), _) if total > 0 && dl >= total => Some(0),
                    (Some(total), Some(rate)) if rate > 0.0 && total > dl => {
                        Some(((total - dl) as f64 / rate) as i64)
                    }
                    _ => None,
                };
            }
            record.snapshot.seq += 1;
            record.push_event();
        }
    }

    /// Подсказка для UI (hint бэкенда: «Подтвердите вход в Telegram»):
    /// снапшот-событие только при изменении значения.
    pub fn set_hint(&self, operation_id: &str, hint: Option<String>) {
        let mut inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        if let Some(record) = inner.get_mut(operation_id) {
            if record.finished || record.snapshot.hint == hint {
                return;
            }
            record.snapshot.hint = hint;
            record.snapshot.seq += 1;
            record.push_event();
        }
    }

    /// Challenge операции сброса пароля: клиент уносит его в
    /// ConfirmPasswordReset после подтверждения в Telegram. Событие —
    /// только при первом значении (повторы дублей не плодят).
    pub fn set_challenge_id(&self, operation_id: &str, challenge_id: String) {
        let mut inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        if let Some(record) = inner.get_mut(operation_id) {
            if record.finished || record.snapshot.challenge_id.is_some() {
                return;
            }
            record.snapshot.challenge_id = Some(challenge_id);
            record.snapshot.seq += 1;
            record.push_event();
        }
    }

    /// Предупреждения операции (не ошибки): снапшот-событие с ростом seq.
    pub fn set_warnings(&self, operation_id: &str, warnings: Vec<String>) {
        let mut inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        if let Some(record) = inner.get_mut(operation_id) {
            if record.finished {
                return;
            }
            record.snapshot.warnings = warnings;
            record.snapshot.seq += 1;
            record.push_event();
        }
    }

    pub fn finish(&self, operation_id: &str, state: &str, error: Option<DomainError>) {
        let mut inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        if let Some(record) = inner.get_mut(operation_id) {
            if record.finished {
                return;
            }
            record.snapshot.state = state.to_string();
            record.snapshot.error = error.map(|mut e| {
                if e.operation_id.is_none() {
                    e.operation_id = Some(operation_id.to_string());
                }
                e
            });
            if record.snapshot.error.is_none() {
                record.snapshot.progress = 1.0;
                if record.snapshot.downloaded_bytes.is_some() {
                    record.snapshot.eta_secs = Some(0);
                }
            }
            record.snapshot.seq += 1;
            record.finished = true;
            record.push_event();
        }
    }

    pub fn snapshot(&self, operation_id: &str) -> Option<OperationSnapshotDomain> {
        let inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        inner.get(operation_id).map(|r| r.snapshot.clone())
    }

    /// Число незавершённых операций по виду (для Health-счётчиков).
    pub fn busy_count(&self, kind: &str) -> u64 {
        let inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        inner
            .values()
            .filter(|r| !r.finished && r.snapshot.kind == kind)
            .count() as u64
    }

    pub fn active_count(&self) -> u64 {
        let inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        inner.values().filter(|r| !r.finished).count() as u64
    }

    pub fn busy_kinds(&self) -> Vec<String> {
        let inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        let mut kinds: Vec<String> = inner
            .values()
            .filter(|r| !r.finished)
            .map(|r| r.snapshot.kind.clone())
            .collect();
        kinds.sort();
        kinds.dedup();
        kinds
    }

    pub fn subscribe(
        &self,
        operation_id: &str,
        from_seq: u64,
    ) -> Result<mpsc::Receiver<OperationSnapshotDomain>> {
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        let initial: Vec<OperationSnapshotDomain>;
        {
            let mut inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
            let record = inner.get_mut(operation_id).ok_or_else(|| {
                DomainError::new(ErrorKind::NotFound, "operation.not_found", false)
            })?;
            let retained: Vec<OperationSnapshotDomain> =
                record.events.iter().cloned().collect();
            initial = match retained.first() {
                None => vec![record.snapshot.clone()],
                Some(first) if from_seq > 0 && first.seq > from_seq + 1 => {
                    // Запрошенный seq уже выпал из ring: первым отдаём текущий
                    // снапшот, клиент ресинкается по нему.
                    vec![record.snapshot.clone()]
                }
                _ => retained
                    .into_iter()
                    // from_seq=0 — replay с самого начала (включая seq=0);
                    // иначе — события строго после виденного клиентом seq.
                    .filter(|s| from_seq == 0 || s.seq > from_seq)
                    .collect(),
            };
            record.subscribers.push(tx.clone());
        }
        for snap in initial {
            let _ = tx.try_send(snap);
        }
        Ok(rx)
    }
}


mod progress;

pub use progress::WeightedProgress;

#[cfg(test)]
mod tests;
