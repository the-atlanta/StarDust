pub mod config;
pub mod manager;
pub(crate) mod probe;
pub(crate) mod queue;
pub mod reporter;
pub mod select;
pub mod sink;
pub(crate) mod threads;

#[cfg(feature = "hyperdx")]
pub mod hyperdx;
#[cfg(feature = "rustrak")]
pub mod rustrak;

pub use config::{parse_threshold, BackendKind, LogLevel, TelemetryConfig};
pub use manager::{capture_error, capture_message, flush_current, init, TelemetryHandle};
#[cfg(feature = "hyperdx")]
pub use probe::hyperdx_alive;
#[cfg(feature = "rustrak")]
pub use probe::rustrak_alive;
pub use reporter::{Level, Reporter};
pub use select::{next_backend, ActiveBackend};
pub use sink::set_log_line_sink;
