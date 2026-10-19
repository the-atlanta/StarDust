//! Tiny priority event bus. Events accumulate during a tick and are drained
//! in (priority asc, seq asc) order, producing one summary string.

pub struct Event {
    pub priority: i32,
    pub seq: u64,
    pub kind: String,
    #[allow(dead_code)]
    pub payload: String,
}

pub struct EventBus {
    pending: Vec<Event>,
    seq: u64,
}

impl EventBus {
    pub fn new() -> Self {
        EventBus {
            pending: Vec::new(),
            seq: 0,
        }
    }

    pub fn push(&mut self, priority: i32, kind: &str, payload: String) {
        let seq = self.seq;
        self.seq += 1;
        self.pending.push(Event {
            priority,
            seq,
            kind: kind.to_string(),
            payload,
        });
    }

    #[allow(dead_code)]
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Schedule the deterministic per-tick events:
    /// scan every 3 ticks, regen every 5, alert every 11.
    pub fn schedule_tick(&mut self, t: u64, entity_count: usize) {
        if t % 3 == 0 {
            self.push(2, "scan", format!("n={}", entity_count));
        }
        if t % 5 == 0 {
            self.push(1, "regen", format!("t={}", t));
        }
        if t % 11 == 0 {
            self.push(0, "alert", format!("t={}", t));
        }
    }

    /// Drain everything, ordered; returns "EV:kind,kind,..." summary.
    pub fn drain_summary(&mut self) -> String {
        self.pending.sort_by(|a, b| {
            a.priority.cmp(&b.priority).then(a.seq.cmp(&b.seq))
        });
        let mut sb = String::with_capacity(8 + self.pending.len() * 8);
        sb.push_str("EV:");
        for (i, ev) in self.pending.iter().enumerate() {
            if i > 0 {
                sb.push(',');
            }
            sb.push_str(&ev.kind);
        }
        self.pending.clear();
        sb
    }
}
