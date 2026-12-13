//! Telemetry manager: owns the reporters and the bounded event queue.
//! `capture_*` only enqueues (never touches reporters/network on the
//! caller thread); the dispatcher thread (see `threads`) sends events.
//! Exposes a process-global handle set by [`init`].

use std::collections::VecDeque;
use std::error::Error;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::config::LogLevel;
use crate::probe::spawn_probe_thread;
use crate::queue::{in_dispatch, lock, push_queue, QueuedEvent, State};
use crate::reporter::{captured_backtrace_text, error_chain, Reporter};
use crate::threads::{install_panic_hook, spawn_dispatcher};
use crate::{ActiveBackend, BackendKind, TelemetryConfig};

static GLOBAL: OnceLock<TelemetryHandle> = OnceLock::new();
static INIT_LOCK: Mutex<()> = Mutex::new(());

pub(crate) struct Inner {
    pub(crate) config: TelemetryConfig,
    pub(crate) hyperdx: Option<Arc<dyn Reporter>>,
    pub(crate) rustrak: Option<Arc<dyn Reporter>>,
    pub(crate) state: Mutex<State>,
    /// Signalled on enqueue, backend switch, and dispatch completion.
    pub(crate) cond: Condvar,
}

impl Inner {
    fn new(config: TelemetryConfig, component: &'static str) -> Self {
        let (hyperdx, rustrak) = build_reporters(&config, component);
        let current = match config.backend {
            BackendKind::HyperDx if hyperdx.is_some() => ActiveBackend::HyperDx,
            BackendKind::Rustrak if rustrak.is_some() => ActiveBackend::Rustrak,
            _ => ActiveBackend::Noop,
        };
        Self {
            config,
            hyperdx,
            rustrak,
            state: Mutex::new(State {
                current,
                queue: VecDeque::new(),
                in_flight: false,
            }),
            cond: Condvar::new(),
        }
    }

    pub(crate) fn reporter_for(&self, backend: ActiveBackend) -> Option<Arc<dyn Reporter>> {
        match backend {
            ActiveBackend::HyperDx => self.hyperdx.clone(),
            ActiveBackend::Rustrak => self.rustrak.clone(),
            ActiveBackend::Noop => None,
        }
    }

    /// A probed-alive backend with no constructed reporter falls back.
    pub(crate) fn effective(&self, next: ActiveBackend, rustrak_alive: bool) -> ActiveBackend {
        match next {
            ActiveBackend::HyperDx if self.hyperdx.is_none() => {
                if rustrak_alive && self.rustrak.is_some() {
                    ActiveBackend::Rustrak
                } else {
                    ActiveBackend::Noop
                }
            }
            ActiveBackend::Rustrak if self.rustrak.is_none() => ActiveBackend::Noop,
            other => other,
        }
    }

    /// Enqueue only: bounded queue, drop-oldest, wake the dispatcher.
    /// Checked against the dispatch reentrancy guard at entry (all paths).
    pub(crate) fn submit(&self, event: QueuedEvent) {
        if self.config.backend == BackendKind::Off || in_dispatch() {
            return;
        }
        {
            let mut state = lock(&self.state);
            push_queue(&mut state.queue, event);
        }
        self.cond.notify_all();
    }

    /// Non-blocking enqueue for the panic hook: drops the event when the
    /// state lock is contended — never blocks, never panics.
    pub(crate) fn try_submit(&self, event: QueuedEvent) -> bool {
        if self.config.backend == BackendKind::Off || in_dispatch() {
            return false;
        }
        match self.state.try_lock() {
            Ok(mut state) => {
                push_queue(&mut state.queue, event);
                drop(state);
                self.cond.notify_all();
                true
            }
            Err(_) => false,
        }
    }

    /// Wait (up to `timeout`) for the queue to drain and any in-flight
    /// batch to finish sending, then flush the current reporter.
    pub(crate) fn flush(&self, timeout: Duration) {
        let started = Instant::now();
        let reporter = {
            let mut state = lock(&self.state);
            loop {
                if state.queue.is_empty() && !state.in_flight {
                    break;
                }
                let Some(remaining) = timeout.checked_sub(started.elapsed()) else {
                    break;
                };
                if remaining.is_zero() {
                    break;
                }
                match self.cond.wait_timeout(state, remaining) {
                    Ok((guard, _)) => state = guard,
                    Err(poisoned) => state = poisoned.into_inner().0,
                }
            }
            self.reporter_for(state.current)
        };
        if let Some(reporter) = reporter {
            reporter.flush(timeout);
        }
    }
}

type Reporters = (Option<Arc<dyn Reporter>>, Option<Arc<dyn Reporter>>);

fn build_reporters(config: &TelemetryConfig, component: &'static str) -> Reporters {
    #[cfg(not(any(feature = "hyperdx", feature = "rustrak")))]
    let _ = (config, component);
    #[cfg(feature = "hyperdx")]
    let hyperdx = match (&config.hyperdx_endpoint, &config.hyperdx_api_key) {
        (Some(endpoint), Some(api_key)) => {
            crate::hyperdx::HyperDxReporter::new(endpoint, api_key, component)
                .map(|r| Arc::new(r) as Arc<dyn Reporter>)
        }
        _ => None,
    };
    #[cfg(not(feature = "hyperdx"))]
    let hyperdx: Option<Arc<dyn Reporter>> = None;
    #[cfg(feature = "rustrak")]
    let rustrak = match &config.rustrak_dsn {
        Some(dsn) => crate::rustrak::RustrakReporter::new(dsn, component)
            .map(|r| Arc::new(r) as Arc<dyn Reporter>),
        _ => None,
    };
    #[cfg(not(feature = "rustrak"))]
    let rustrak: Option<Arc<dyn Reporter>> = None;
    (hyperdx, rustrak)
}

/// Cloneable handle to the telemetry manager.
#[derive(Clone)]
pub struct TelemetryHandle {
    inner: Arc<Inner>,
}

impl TelemetryHandle {
    pub fn capture_error(&self, error: &(dyn Error + Send + Sync), context: &str) {
        if self.inner.config.backend == BackendKind::Off || in_dispatch() {
            return;
        }
        // Chain + backtrace are captured here, at the call site, and
        // stored in the queued event — dispatch never re-derives them.
        self.inner.submit(QueuedEvent::Error {
            chain: error_chain(error),
            backtrace: captured_backtrace_text(),
            context: context.to_string(),
        });
    }

    pub fn capture_message(&self, level: LogLevel, target: &str, message: &str) {
        if level < self.inner.config.log_threshold || in_dispatch() {
            return;
        }
        self.inner.submit(QueuedEvent::Message {
            level,
            target: target.to_string(),
            message: message.to_string(),
        });
    }

    /// Wait (up to `timeout`) for the queue to drain and any in-flight
    /// batch to finish sending, then flush the current reporter.
    pub fn flush(&self, timeout: Duration) {
        self.inner.flush(timeout);
    }

    /// The backend currently selected (diagnostic API).
    pub fn current_backend(&self) -> ActiveBackend {
        lock(&self.inner.state).current
    }
}

/// Initialize the process-global telemetry manager. A second call returns
/// the existing handle. The panic hook is installed immediately (chaining
/// any previous hook), the dispatcher thread starts, and in Auto mode a
/// probing thread selects the backend (init never probes synchronously).
pub fn init(config: TelemetryConfig, component: &'static str) -> TelemetryHandle {
    if let Some(handle) = GLOBAL.get() {
        return handle.clone();
    }
    let _guard = lock(&INIT_LOCK);
    if let Some(handle) = GLOBAL.get() {
        return handle.clone();
    }
    let inner = Arc::new(Inner::new(config, component));
    spawn_dispatcher(inner.clone());
    let handle = TelemetryHandle {
        inner: inner.clone(),
    };
    let _ = GLOBAL.set(handle.clone());
    install_panic_hook(inner.clone());
    if inner.config.backend == BackendKind::Auto {
        spawn_probe_thread(inner);
    }
    handle
}

/// Forward an error to the global manager, if initialized.
pub fn capture_error(error: &(dyn Error + Send + Sync), context: &str) {
    if let Some(handle) = GLOBAL.get() {
        handle.capture_error(error, context);
    }
}

/// Forward a log message to the global manager, if initialized.
pub fn capture_message(level: LogLevel, target: &str, message: &str) {
    if let Some(handle) = GLOBAL.get() {
        handle.capture_message(level, target, message);
    }
}

/// Flush the currently active backend, if any.
pub fn flush_current(timeout: Duration) {
    if let Some(handle) = GLOBAL.get() {
        handle.flush(timeout);
    }
}
