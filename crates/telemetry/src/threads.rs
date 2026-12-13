//! Background threads owned by the manager: the event dispatcher (the
//! only thread that ever calls reporters / touches the network) and the
//! panic-hook installation.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use crate::manager::Inner;
use crate::queue::{dispatch_event, in_dispatch, lock, QueuedEvent};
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
                dispatch_event(&reporter, event);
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
