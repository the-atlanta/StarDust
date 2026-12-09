//! Реестр долгих операций: `operation_id`, фазы, монотонный прогресс,
//! replay-снапшоты для `SubscribeOperation` (ring 256 событий на операцию).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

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
}

#[derive(Debug)]
struct OperationRecord {
    snapshot: OperationSnapshotDomain,
    events: VecDeque<OperationSnapshotDomain>,
    subscribers: Vec<mpsc::Sender<OperationSnapshotDomain>>,
    finished: bool,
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
        };
        let mut record = OperationRecord {
            snapshot,
            events: VecDeque::new(),
            subscribers: Vec::new(),
            finished: false,
        };
        record.events.push_back(record.snapshot.clone());
        self.inner
            .lock()
            .expect("OperationRegistry mutex отравлен")
            .insert(operation_id.clone(), record);
        operation_id
    }

    pub fn set_phase(&self, operation_id: &str, phase: &str, progress: f64) {
        let mut inner = self.inner.lock().expect("OperationRegistry mutex отравлен");
        if let Some(record) = inner.get_mut(operation_id) {
            if record.finished {
                return;
            }
            let clamped = progress.clamp(0.0, 1.0);
            record.snapshot.progress = clamped.max(record.snapshot.progress);
            record.snapshot.phase = phase.to_string();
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

/// Взвешенный прогресс по фазам: монотонно, clamp `0.0..=1.0`,
/// сумма весов нормируется.
#[derive(Debug, Clone)]
pub struct WeightedProgress {
    weights: Vec<u32>,
    total: u32,
    last: f64,
}

impl WeightedProgress {
    pub fn new(weights: &[u32]) -> Self {
        Self {
            weights: weights.to_vec(),
            total: weights.iter().sum(),
            last: 0.0,
        }
    }

    pub fn advance_to(&mut self, phase_index: usize) -> f64 {
        let value = if self.weights.is_empty() {
            1.0
        } else if phase_index >= self.weights.len() {
            1.0
        } else if self.total == 0 {
            ((phase_index + 1) as f64 / self.weights.len() as f64).clamp(0.0, 1.0)
        } else {
            let cum: u32 = self.weights[..=phase_index].iter().sum();
            (cum as f64 / self.total as f64).clamp(0.0, 1.0)
        };
        let value = value.max(self.last);
        self.last = value;
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::idgen::DeterministicIdGen;

    #[test]
    fn weighted_progress_is_monotonic_and_clamped() {
        let mut progress = WeightedProgress::new(&[1, 3, 6]);
        assert!((progress.advance_to(0) - 0.1).abs() < 1e-9);
        assert!((progress.advance_to(1) - 0.4).abs() < 1e-9);
        // Назад не идём.
        assert!((progress.advance_to(0) - 0.4).abs() < 1e-9);
        assert_eq!(progress.advance_to(2), 1.0);
        assert_eq!(progress.advance_to(99), 1.0);
    }

    #[tokio::test]
    async fn registry_replays_and_reports_busy() {
        let registry = OperationRegistry::new(Arc::new(DeterministicIdGen::new(7)));
        let op = registry.register("auth-login");
        assert_eq!(registry.busy_kinds(), vec!["auth-login".to_string()]);
        registry.set_phase(&op, "auth.polling", 0.25);
        registry.set_phase(&op, "auth.polling", 0.1); // монотонность
        let snap = registry.snapshot(&op).unwrap();
        assert_eq!(snap.progress, 0.25);

        let mut rx = registry.subscribe(&op, 0).unwrap();
        assert_eq!(rx.recv().await.unwrap().seq, 0);
        assert_eq!(rx.recv().await.unwrap().phase, "auth.polling");
        assert_eq!(rx.recv().await.unwrap().seq, 2);

        registry.finish(&op, "succeeded", None);
        let last = rx.recv().await.unwrap();
        assert_eq!(last.state, "succeeded");
        assert_eq!(last.progress, 1.0);
        assert!(registry.busy_kinds().is_empty());

        assert!(registry.subscribe("missing", 0).is_err());
    }
}
