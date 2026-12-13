//! Background threads owned by the manager: the event dispatcher (the
//! only thread that ever calls reporters / touches the network) and the
//! panic-hook installation.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use crate::manager::Inner;
use crate::queue::{dispatch_event, in_dispatch, lock, take_pending_backtrace, QueuedEvent};
use crate::reporter::{captured_backtrace_text, ErrorInfo};

/// Spawn the dispatcher loop: wait until the queue is non-empty and a
/// reporter is selected, pop the whole batch under a short lock, dispatch
/// outside the lock, then clear `in_flight` and wake flush waiters.
pub(crate) fn spawn_dispatcher(inner: Arc<Inner>) {
    let _ = std::thread::Builder::new()
        .name("telemetry-dispatch".to_string())
        .spawn(move || loop {
            let (batch, reporter) = {
                let mut state = lock(&inner.state);
                let reporter = loop {
                    if !state.queue.is_empty() {
                        if let Some(reporter) = inner.reporter_for(state.current) {
                            break reporter;
                        }
                    }
                    state = inner
                        .cond
                        .wait(state)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                };
                let batch: Vec<QueuedEvent> = state.queue.drain(..).collect();
                state.in_flight = true;
                (batch, reporter)
            };
            for event in &batch {
                // A panicking reporter must never kill the only
                // dispatcher thread: catch per event, clear the pending
                // backtrace slot, warn via the log-line sink, and keep
                // dispatching the rest of the batch. `in_flight` is
                // reset below after the batch on every path (the catch
                // guarantees this loop always reaches the reset), so
                // flush waiters are never stranded.
                let panicked = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    dispatch_event(&reporter, event);
                }))
                .is_err();
                if panicked {
                    let _ = take_pending_backtrace();
                    crate::sink::log_line(
                        "telemetry: warning: reporter panicked during dispatch, event dropped",
                    );
                }
            }
            lock(&inner.state).in_flight = false;
            inner.cond.notify_all();
        });
}

/// Install the panic hook immediately, chaining the previous hook. The
/// capture attempt is enqueue-only via `try_submit` (drops the event if
/// the lock is contended) wrapped in `catch_unwind`, and the previous
/// hook is always invoked afterwards — nothing here may suppress it.
pub(crate) fn install_panic_hook(inner: Arc<Inner>) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic payload".to_string()
        };
        let mut message = format!("panic: {payload}");
        if let Some(location) = info.location() {
            message.push_str(&format!(
                " at {}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            ));
        }
        if !in_dispatch() {
            let attempt = AssertUnwindSafe(|| {
                let event = QueuedEvent::Error {
                    chain: vec![ErrorInfo {
                        ty: "panic".to_string(),
                        message: message.clone(),
                    }],
                    backtrace: captured_backtrace_text(),
                    context: "panic".to_string(),
                };
                inner.try_submit(event);
            });
            let _ = std::panic::catch_unwind(attempt);
        }
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::error::Error as StdError;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    use crate::queue::State;
    use crate::reporter::{Level, Reporter};
    use crate::{ActiveBackend, BackendKind, LogLevel, TelemetryConfig};

    /// Fake reporter that panics on its first record, then works.
    struct PanicOnceReporter {
        calls: Arc<AtomicUsize>,
        delivered: Arc<Mutex<Vec<String>>>,
        flushed: Arc<AtomicBool>,
    }

    impl PanicOnceReporter {
        fn record(&self, message: String) {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("reporter boom");
            }
            self.delivered.lock().unwrap().push(message);
        }
    }

    impl Reporter for PanicOnceReporter {
        fn capture_error(&self, _error: &(dyn StdError + Send + Sync), _context: &str) {
            self.record("error-event".to_string());
        }

        fn capture_message(&self, _level: Level, _target: &str, message: &str) {
            self.record(message.to_string());
        }

        fn flush(&self, _timeout: Duration) {
            self.flushed.store(true, Ordering::SeqCst);
        }
    }

    fn message_event(text: &str) -> QueuedEvent {
        QueuedEvent::Message {
            level: LogLevel::Warn,
            target: "test".to_string(),
            message: text.to_string(),
        }
    }

    #[test]
    fn dispatcher_survives_reporter_panic_and_flush_completes() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink_lines = lines.clone();
        crate::sink::set_log_line_sink(Arc::new(move |line: &str| {
            sink_lines.lock().unwrap().push(line.to_string());
        }));

        let delivered = Arc::new(Mutex::new(Vec::<String>::new()));
        let flushed = Arc::new(AtomicBool::new(false));
        let reporter = PanicOnceReporter {
            calls: Arc::new(AtomicUsize::new(0)),
            delivered: delivered.clone(),
            flushed: flushed.clone(),
        };
        let inner = Arc::new(Inner {
            config: TelemetryConfig {
                backend: BackendKind::HyperDx,
                ..TelemetryConfig::default()
            },
            hyperdx: Some(Arc::new(reporter)),
            rustrak: None,
            state: Mutex::new(State {
                current: ActiveBackend::HyperDx,
                queue: VecDeque::new(),
                in_flight: false,
            }),
            cond: Condvar::new(),
        });
        spawn_dispatcher(inner.clone());

        inner.submit(message_event("first-panics"));
        inner.submit(message_event("second-delivered"));

        let started = Instant::now();
        inner.flush(Duration::from_secs(2));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "flush completes after reporter panic (dispatcher alive, in_flight reset)"
        );
        assert_eq!(
            delivered.lock().unwrap().as_slice(),
            ["second-delivered"],
            "event after the panicking one was still dispatched"
        );
        assert!(flushed.load(Ordering::SeqCst), "reporter flush was called");
        assert!(
            lines
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.contains("reporter panicked")),
            "panic warning emitted through the log-line sink"
        );

        // Dispatcher is still alive for later events.
        inner.submit(message_event("third-delivered"));
        inner.flush(Duration::from_secs(2));
        assert_eq!(
            delivered.lock().unwrap().as_slice(),
            ["second-delivered", "third-delivered"]
        );
    }
}
