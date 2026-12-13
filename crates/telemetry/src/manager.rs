//! Telemetry manager: owns the reporters, the bounded pre-selection queue,
//! the background probe thread (Auto mode, see [`crate::probe`]), and the
//! panic hook. Exposes a process-global handle set by [`init`].

use std::collections::VecDeque;
use std::error::Error;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use crate::config::LogLevel;
use crate::probe::spawn_probe_thread;
use crate::queue::{
    dispatch_event, in_dispatch, lock, push_queue, QueuedEvent, State, StoredError,
};
use crate::reporter::{first_line_truncated, Reporter};
use crate::{ActiveBackend, BackendKind, TelemetryConfig};

const TYPE_MAX_CHARS: usize = 128;

static GLOBAL: OnceLock<TelemetryHandle> = OnceLock::new();
static INIT_LOCK: Mutex<()> = Mutex::new(());

pub(crate) struct Inner {
    pub(crate) config: TelemetryConfig,
    hyperdx: Option<Arc<dyn Reporter>>,
    rustrak: Option<Arc<dyn Reporter>>,
    pub(crate) state: Mutex<State>,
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
            }),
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

    /// Dispatch directly when a backend is active and nothing is queued;
    /// otherwise enqueue (dropping the oldest at capacity) and drain if a
    /// backend has since become active.
    pub(crate) fn submit(&self, event: QueuedEvent) {
        if self.config.backend == BackendKind::Off {
            return;
        }
        enum Path {
            Direct(Arc<dyn Reporter>),
            Queued,
        }
        let path = {
            let mut state = lock(&self.state);
            if state.current != ActiveBackend::Noop && state.queue.is_empty() {
                match self.reporter_for(state.current) {
                    Some(reporter) => Path::Direct(reporter),
                    None => {
                        push_queue(&mut state.queue, event.clone());
                        Path::Queued
                    }
                }
            } else {
                push_queue(&mut state.queue, event.clone());
                if state.current != ActiveBackend::Noop {
                    self.drain_locked(&mut state);
                }
                Path::Queued
            }
        };
        if let Path::Direct(reporter) = path {
            dispatch_event(&reporter, &event);
        }
    }

    pub(crate) fn drain_locked(&self, state: &mut State) {
        let Some(reporter) = self.reporter_for(state.current) else {
            return;
        };
        while let Some(event) = state.queue.pop_front() {
            dispatch_event(&reporter, &event);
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
        if self.inner.config.backend == BackendKind::Off {
            return;
        }
        self.inner.submit(QueuedEvent::Error {
            message: error.to_string(),
            ty: first_line_truncated(&format!("{error:?}"), TYPE_MAX_CHARS),
            context: context.to_string(),
        });
    }

    pub fn capture_message(&self, level: LogLevel, target: &str, message: &str) {
        if level < self.inner.config.log_threshold {
            return;
        }
        self.inner.submit(QueuedEvent::Message {
            level,
            target: target.to_string(),
            message: message.to_string(),
        });
    }

    pub fn flush(&self, timeout: Duration) {
        let reporter = {
            let state = lock(&self.inner.state);
            self.inner.reporter_for(state.current)
        };
        if let Some(reporter) = reporter {
            reporter.flush(timeout);
        }
    }
}

/// Initialize the process-global telemetry manager. A second call returns
/// the existing handle. The panic hook is installed immediately (chaining
/// any previous hook); in Auto mode a probing thread selects the backend.
pub fn init(config: TelemetryConfig, component: &'static str) -> TelemetryHandle {
    if let Some(handle) = GLOBAL.get() {
        return handle.clone();
    }
    let _guard = lock(&INIT_LOCK);
    if let Some(handle) = GLOBAL.get() {
        return handle.clone();
    }
    let inner = Arc::new(Inner::new(config, component));
    let handle = TelemetryHandle {
        inner: inner.clone(),
    };
    let _ = GLOBAL.set(handle.clone());
    install_panic_hook(handle.clone());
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

fn install_panic_hook(handle: TelemetryHandle) {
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
            let error = StoredError {
                message,
                ty: "panic".to_string(),
            };
            handle.capture_error(&error, "panic");
        }
        previous(info);
    }));
}
